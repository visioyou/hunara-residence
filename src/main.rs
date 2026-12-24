use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    extract::{ConnectInfo, DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Json, Response},
    routing::{delete, get, patch, post, put},
    Router,
};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveTime, Timelike};
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard},
};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::{ServeDir, ServeFile},
};

#[derive(Clone)]
struct AppState {
    db: Arc<Mutex<Connection>>,
}

/// Logo Hunara yang dipakai sebagai foto profil awal Admin Pengelola.
const ADMIN_LOGO_PNG: &[u8] = include_bytes!("../frontend/public/logo.png");

fn admin_logo_avatar_data() -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity((ADMIN_LOGO_PNG.len() + 2) / 3 * 4);
    for chunk in ADMIN_LOGO_PNG.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let value = (b0 << 16) | (b1 << 8) | b2;
        encoded.push(TABLE[((value >> 18) & 63) as usize] as char);
        encoded.push(TABLE[((value >> 12) & 63) as usize] as char);
        encoded.push(if chunk.len() > 1 {
            TABLE[((value >> 6) & 63) as usize] as char
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            TABLE[(value & 63) as usize] as char
        } else {
            '='
        });
    }
    format!("data:image/png;base64,{encoded}")
}

/// Kunci database yang tahan racun: bila sebuah handler panic selagi
/// memegang kunci, kunci berikutnya tetap bisa diambil (isi koneksi
/// SQLite tidak rusak oleh panic Rust), jadi API tidak mati permanen.
fn lock_db(state: &AppState) -> MutexGuard<'_, Connection> {
    state.db.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Serialize)]
struct User {
    id: i64,
    username: String,
    name: String,
    role: String,
    house_id: Option<i64>,
    house_label: Option<String>,
    active: bool,
    must_change_password: bool,
    /// Foto profil (data URI) milik pengguna ini sendiri. Hanya dikirim
    /// pada respons akun pemiliknya (login, /me, ganti kata sandi, unggah
    /// foto) dan pada daftar pengguna khusus admin.
    avatar_data: Option<String>,
}

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

fn err(code: StatusCode, msg: &str) -> ApiError {
    ApiError(code, msg.to_string())
}
fn bad(msg: &str) -> ApiError {
    err(StatusCode::BAD_REQUEST, msg)
}
fn forbidden() -> ApiError {
    err(StatusCode::FORBIDDEN, "Anda tidak punya akses untuk tindakan ini.")
}
fn not_found() -> ApiError {
    err(StatusCode::NOT_FOUND, "Data tidak ditemukan.")
}
fn db_err(e: rusqlite::Error) -> ApiError {
    eprintln!("database error: {e}");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Terjadi kesalahan pada server.")
}

fn now_str() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}
fn today() -> NaiveDate {
    Local::now().date_naive()
}
fn current_period() -> String {
    let t = today();
    format!("{:04}-{:02}", t.year(), t.month())
}

fn hash_password(password: &str) -> String {
    // Garam acak 16 byte yang dikodekan ke base64 tanpa padding,
    // sesuai format yang diterima SaltString.
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    let mut encoded = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        encoded.push(ALPHABET[(n >> 18) as usize & 63] as char);
        encoded.push(ALPHABET[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            encoded.push(ALPHABET[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            encoded.push(ALPHABET[n as usize & 63] as char);
        }
    }
    let salt = SaltString::from_b64(&encoded).expect("garam kata sandi");
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .expect("hash password")
        .to_string()
}

fn verify_password(password: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

fn token_hash(token: &str) -> String {
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    format!("{:x}", h.finalize())
}

fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn user_from_row(row: &Row) -> rusqlite::Result<User> {
    Ok(User {
        id: row.get(0)?,
        username: row.get(1)?,
        name: row.get(2)?,
        role: row.get(3)?,
        house_id: row.get(4)?,
        house_label: row.get(5)?,
        active: row.get::<_, i64>(6).unwrap_or(1) != 0,
        must_change_password: row.get::<_, i64>(7).unwrap_or(0) != 0,
        avatar_data: row.get::<_, Option<String>>(8).unwrap_or(None),
    })
}

const USER_SELECT: &str = "SELECT u.id, u.username, u.name, u.role, u.house_id, \
    CASE WHEN h.id IS NULL THEN NULL ELSE 'Blok ' || h.block || ' No. ' || h.number END, \
    COALESCE(u.active,1), COALESCE(u.must_change_password,0), u.avatar_data \
    FROM users u LEFT JOIN houses h ON h.id = u.house_id";

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|v| v.to_string())
}

fn auth_user(state: &AppState, headers: &HeaderMap) -> ApiResult<User> {
    let user = auth_user_relaxed(state, headers)?;
    if user.must_change_password {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Kata sandi awal wajib diganti dulu sebelum memakai Hunara.",
        ));
    }
    Ok(user)
}

/// Seperti auth_user, tetapi mengizinkan pengguna yang kata sandi awalnya
/// belum diganti (untuk /me, ganti kata sandi, dan keluar).
fn auth_user_relaxed(state: &AppState, headers: &HeaderMap) -> ApiResult<User> {
    let token = bearer_token(headers)
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "Silakan masuk terlebih dahulu."))?;
    let token = token.as_str();
    let db = lock_db(&state);
    let user = db
        .query_row(
            &format!(
                "{USER_SELECT} JOIN sessions s ON s.user_id = u.id \
                 WHERE s.token_hash = ?1 AND s.expires_at > ?2 AND COALESCE(u.active,1)=1"
            ),
            params![token_hash(token), now_str()],
            user_from_row,
        )
        .optional()
        .map_err(db_err)?;
    user.ok_or_else(|| err(StatusCode::UNAUTHORIZED, "Sesi berakhir. Silakan masuk lagi."))
}

fn require_role(user: &User, roles: &[&str]) -> ApiResult<()> {
    if roles.contains(&user.role.as_str()) {
        Ok(())
    } else {
        Err(forbidden())
    }
}

/// Batas halaman yang wajar. Nomor halaman raksasa (mis.
/// page=9223372036854775807) dibatasi di sini agar perhitungan offset
/// tidak overflow dan tidak membuat handler panic.
const MAX_PAGE: i64 = 100_000;
const MAX_PER_PAGE: i64 = 100;

fn page_params(q: &HashMap<String, String>) -> (i64, i64) {
    let page = q
        .get("page")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1)
        .clamp(1, MAX_PAGE);
    let per_page = q
        .get("per_page")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(10)
        .clamp(1, MAX_PER_PAGE);
    (page, per_page)
}

/// Offset pagination yang tidak pernah overflow.
fn page_offset(page: i64, per_page: i64) -> i64 {
    page.saturating_sub(1)
        .saturating_mul(per_page)
        .clamp(0, MAX_PAGE.saturating_mul(MAX_PER_PAGE))
}

fn paged(items: Vec<Value>, total: i64, page: i64, per_page: i64) -> Value {
    let per_page = per_page.clamp(1, MAX_PER_PAGE);
    let page = page.clamp(1, MAX_PAGE);
    let total_pages = if total <= 0 {
        1
    } else {
        (total - 1) / per_page + 1
    };
    json!({
        "items": items,
        "total": total,
        "page": page,
        "per_page": per_page,
        "total_pages": total_pages
    })
}

fn clean(value: &str) -> String {
    value.trim().to_string()
}

/// Nominal tagihan/pengeluaran maksimum yang wajar: Rp1 miliar.
/// Nominal ekstrem ditolak agar ringkasan keuangan tidak overflow.
const MAX_AMOUNT: i64 = 1_000_000_000;

fn valid_amount(amount: i64) -> bool {
    (1..=MAX_AMOUNT).contains(&amount)
}
fn amount_error() -> ApiError {
    bad("Nominal harus antara Rp1 dan Rp1.000.000.000.")
}

/// Batas panjang teks masukan (dihitung per karakter).
fn check_len(label: &str, value: &str, max: usize) -> ApiResult<()> {
    if value.trim().chars().count() > max {
        Err(bad(&format!("{label} terlalu panjang. Maksimal {max} karakter.")))
    } else {
        Ok(())
    }
}

/// Jumlah uang dari query SUM yang aman dari overflow integer SQLite:
/// dihitung sebagai REAL lalu dibatasi ke rentang i64.
fn sum_i64(db: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> i64 {
    let v: f64 = db
        .query_row(sql, params, |r| r.get::<_, Option<f64>>(0))
        .ok()
        .flatten()
        .unwrap_or(0.0);
    if !v.is_finite() {
        0
    } else {
        v.clamp(i64::MIN as f64, i64::MAX as f64) as i64
    }
}

/// Escape karakter khusus LIKE agar % dan _ pada pencarian dicari apa adanya.
fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
fn like_pattern(value: &str) -> String {
    let capped: String = value.trim().chars().take(100).collect();
    format!("%{}%", escape_like(&capped))
}

/// Status rumah selalu mengikuti ada/tidaknya penghuni.
fn sync_house_status(db: &Connection, house_id: i64) {
    let _ = db.execute(
        "UPDATE houses SET status = CASE WHEN EXISTS(SELECT 1 FROM residents WHERE house_id = ?1) \
         THEN 'dihuni' ELSE 'kosong' END WHERE id = ?1",
        params![house_id],
    );
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    let v = value.trim();
    if v.len() != 10 {
        return None;
    }
    let d = NaiveDate::parse_from_str(v, "%Y-%m-%d").ok()?;
    if d.format("%Y-%m-%d").to_string() == v {
        Some(d)
    } else {
        None
    }
}

/// Terima "22:00" maupun "22:00", kembalikan bentuk baku "22:00".
fn parse_time(value: &str) -> Option<String> {
    let v = value.trim().replace('.', ":");
    let t = NaiveTime::parse_from_str(&v, "%H:%M").ok()?;
    Some(format!("{:02}:{:02}", t.hour(), t.minute()))
}

fn valid_period_strict(period: &str) -> bool {
    let parts: Vec<&str> = period.split('-').collect();
    parts.len() == 2
        && parts[0].len() == 4
        && parts[1].len() == 2
        && parts[0]
            .parse::<i64>()
            .map(|y| (2000..=2100).contains(&y))
            .unwrap_or(false)
        && parts[1]
            .parse::<u32>()
            .map(|m| (1..=12).contains(&m))
            .unwrap_or(false)
}

fn check_month_param(month: &str) -> ApiResult<()> {
    if month.is_empty() || valid_period_strict(month) {
        Ok(())
    } else {
        Err(bad("Bulan tidak valid. Gunakan format tahun-bulan, contoh 2026-12."))
    }
}

/// Kode pemulihan admin: mudah dibaca, disimpan ter-hash, sekali pakai.
fn new_recovery_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 12];
    rand::rng().fill_bytes(&mut bytes);
    let chars: Vec<char> = bytes
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    format!(
        "HNR-{}-{}-{}",
        chars[0..4].iter().collect::<String>(),
        chars[4..8].iter().collect::<String>(),
        chars[8..12].iter().collect::<String>()
    )
}
fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase()
}

/// Rate limit percobaan masuk/reset/lupa kata sandi per kunci.
/// Kunci login/reset/forgot selalu menyertakan alamat IP pemanggil
/// (mis. "login:203.0.113.7:admin"), jadi orang lain yang menebak-nebak
/// dari IP berbeda tidak bisa mengunci akun admin dari IP admin sendiri.
/// Jeda bertahap: makin banyak gagal, makin lama jedanya.
const MAX_LOGIN_FAILURES: i64 = 5;

fn lock_minutes_for(failures: i64, threshold: i64) -> i64 {
    // 1, 2, 5, 10, 15, lalu maksimal 30 menit.
    match failures - threshold {
        i64::MIN..=0 => 1,
        1 => 2,
        2 => 5,
        3 => 10,
        4 => 15,
        _ => 30,
    }
}

fn login_lock_remaining(db: &Connection, key: &str) -> Option<i64> {
    let locked_until: Option<String> = db
        .query_row(
            "SELECT locked_until FROM login_attempts WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    let locked_until = locked_until?;
    if locked_until > now_str() {
        let until = chrono::NaiveDateTime::parse_from_str(&locked_until, "%Y-%m-%d %H:%M:%S").ok()?;
        let secs = (until - Local::now().naive_local()).num_seconds().max(1);
        Some((secs + 59) / 60)
    } else {
        None
    }
}

/// Catat satu kegagalan/permintaan pada kunci. `threshold` adalah jumlah
/// yang memicu jeda; sesudah itu jeda memanjang bertahap. Riwayat lama
/// (lebih dari 1 jam tanpa percobaan dan tidak sedang terkunci) direset.
fn record_attempt(db: &Connection, key: &str, threshold: i64) {
    let now = now_str();
    let stale = (Local::now() - Duration::hours(1))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let _ = db.execute(
        "INSERT INTO login_attempts (key, failures, locked_until, updated_at) VALUES (?1, 1, NULL, ?2) \
         ON CONFLICT(key) DO UPDATE SET \
           failures = CASE WHEN (locked_until IS NULL OR locked_until <= ?2) AND updated_at <= ?3 THEN 1 ELSE failures + 1 END, \
           locked_until = CASE WHEN (locked_until IS NULL OR locked_until <= ?2) AND updated_at <= ?3 THEN NULL ELSE locked_until END, \
           updated_at = ?2",
        params![key, now, stale],
    );
    let failures: i64 = db
        .query_row("SELECT failures FROM login_attempts WHERE key = ?1", params![key], |r| r.get(0))
        .unwrap_or(0);
    if failures >= threshold {
        let minutes = lock_minutes_for(failures, threshold);
        let until = (Local::now() + Duration::minutes(minutes))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let _ = db.execute(
            "UPDATE login_attempts SET locked_until = ?1 WHERE key = ?2",
            params![until, key],
        );
    }
}
fn record_login_failure(db: &Connection, key: &str) {
    record_attempt(db, key, MAX_LOGIN_FAILURES);
}
fn clear_login_failures(db: &Connection, key: &str) {
    let _ = db.execute("DELETE FROM login_attempts WHERE key = ?1", params![key]);
}

/// Kunci rate limit per IP + akun. IP diambil dari koneksi TCP langsung,
/// bukan header yang bisa dipalsukan pemanggil.
fn attempt_key(kind: &str, addr: &SocketAddr, username: &str) -> String {
    format!("{kind}:{}:{username}", addr.ip())
}

fn notify(db: &Connection, user_id: i64, kind: &str, title: &str, body: &str) {
    let _ = db.execute(
        "INSERT INTO notifications (user_id, kind, title, body, is_read, created_at) VALUES (?1,?2,?3,?4,0,?5)",
        params![user_id, kind, title, body, now_str()],
    );
}
fn notify_roles(db: &Connection, roles: &[&str], kind: &str, title: &str, body: &str) {
    if let Ok(mut stmt) = db.prepare("SELECT id FROM users WHERE COALESCE(active,1)=1") {
        let ids: Vec<(i64,String)> = stmt.query_map([], |r| Ok((r.get(0)?, String::new()))).map(|rows| rows.filter_map(|r| r.ok()).collect()).unwrap_or_default();
        drop(stmt);
        // role dicek terpisah agar sederhana
        for (id, _) in ids {
            let role: String = db.query_row("SELECT role FROM users WHERE id=?1", params![id], |r| r.get(0)).unwrap_or_default();
            if roles.contains(&role.as_str()) { notify(db, id, kind, title, body); }
        }
    }
}
fn notify_house(db: &Connection, house_id: i64, kind: &str, title: &str, body: &str) {
    if let Ok(mut stmt) = db.prepare("SELECT id FROM users WHERE house_id=?1 AND COALESCE(active,1)=1") {
        let ids: Vec<i64> = stmt.query_map(params![house_id], |r| r.get(0)).map(|rows| rows.filter_map(|r| r.ok()).collect()).unwrap_or_default();
        drop(stmt);
        for id in ids { notify(db, id, kind, title, body); }
    }
}
fn notify_all(db: &Connection, kind: &str, title: &str, body: &str, except: i64) {
    if let Ok(mut stmt) = db.prepare("SELECT id FROM users WHERE COALESCE(active,1)=1 AND id != ?1") {
        let ids: Vec<i64> = stmt.query_map(params![except], |r| r.get(0)).map(|rows| rows.filter_map(|r| r.ok()).collect()).unwrap_or_default();
        drop(stmt);
        for id in ids { notify(db, id, kind, title, body); }
    }
}
const MAX_IMAGE_BYTES: usize = 2_000_000;

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (i, chunk) in bytes.chunks(4).enumerate() {
        let last = (i + 1) * 4 == bytes.len();
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        if pad > 0 && (!last || pad > 2 || chunk[4 - pad..].iter().any(|&c| c != b'=')) {
            return None;
        }
        let mut n: u32 = 0;
        for &c in chunk {
            n = (n << 6) | if c == b'=' { 0 } else { val(c)? };
        }
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// CRC-32 (IEEE) untuk memeriksa chunk PNG tanpa dependensi tambahan.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// PNG utuh: tanda tangan benar, chunk pertama IHDR, setiap chunk
/// panjangnya masuk akal dan CRC-nya cocok, ada IDAT berisi aliran zlib
/// yang kepalanya valid, dan file berakhir tepat di IEND. PNG terpotong
/// (tanpa IEND / chunk menggantung) ditolak.
fn png_whole(bytes: &[u8]) -> bool {
    if bytes.len() < 8 + 25 + 12
        || !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
    {
        return false;
    }
    let mut i = 8usize;
    let mut first = true;
    let mut seen_idat = false;
    let mut idat_head: Vec<u8> = Vec::new();
    loop {
        if i + 12 > bytes.len() {
            return false;
        }
        let len = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        let kind = &bytes[i + 4..i + 8];
        if !kind.iter().all(|c| c.is_ascii_alphabetic()) {
            return false;
        }
        let data_start = i + 8;
        let Some(data_end) = data_start.checked_add(len) else {
            return false;
        };
        if data_end + 4 > bytes.len() {
            return false;
        }
        let stored_crc = u32::from_be_bytes([
            bytes[data_end],
            bytes[data_end + 1],
            bytes[data_end + 2],
            bytes[data_end + 3],
        ]);
        if crc32(&bytes[i + 4..data_end]) != stored_crc {
            return false;
        }
        if first {
            if kind != b"IHDR" || len != 13 {
                return false;
            }
            first = false;
        }
        match kind {
            b"IDAT" => {
                if len == 0 {
                    return false;
                }
                seen_idat = true;
                if idat_head.len() < 2 {
                    idat_head.extend_from_slice(&bytes[data_start..data_end.min(data_start + 2)]);
                }
            }
            b"IEND" => {
                // IEND harus chunk terakhir dan file berakhir tepat di situ.
                return len == 0 && seen_idat && data_end + 4 == bytes.len() && zlib_head_ok(&idat_head);
            }
            _ => {}
        }
        i = data_end + 4;
    }
}

/// Kepala aliran zlib (IDAT PNG): metode deflate dan cek FCHECK valid.
fn zlib_head_ok(head: &[u8]) -> bool {
    head.len() >= 2
        && head[0] & 0x0f == 8
        && (((head[0] as u16) << 8) | head[1] as u16) % 31 == 0
}

/// JPEG utuh: segmen-segmen berpanjang valid, ada tabel kuantisasi (DQT),
/// tabel Huffman (DHT), Start of Frame, lalu Start of Scan yang data
/// entropinya ditelusuri (byte stuffing FF00 dan penanda restart RSTn
/// dilewati) sampai EOI (FFD9) tepat di akhir file. JPEG terpotong atau
/// yang hanya ditempeli FFD9 di akhir data acak ditolak.
fn jpeg_whole(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || !bytes.starts_with(&[0xff, 0xd8]) {
        return false;
    }
    let mut i = 2usize;
    let (mut seen_dqt, mut seen_dht, mut seen_sof) = (false, false, false);
    loop {
        // Penanda: FF (boleh ada FF pengisi) diikuti byte penanda bukan 00/FF.
        if i + 1 >= bytes.len() || bytes[i] != 0xff {
            return false;
        }
        let mut marker = bytes[i + 1];
        let mut marker_at = i;
        while marker == 0xff {
            marker_at += 1;
            if marker_at + 1 >= bytes.len() {
                return false;
            }
            marker = bytes[marker_at + 1];
        }
        if marker == 0x00 || marker == 0xd8 {
            return false;
        }
        if marker == 0xd9 {
            // EOI sebelum ada data gambar: bukan JPEG utuh.
            return false;
        }
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            i = marker_at + 2;
            continue;
        }
        if marker_at + 4 > bytes.len() {
            return false;
        }
        let seg_len = u16::from_be_bytes([bytes[marker_at + 2], bytes[marker_at + 3]]) as usize;
        if seg_len < 2 || marker_at + 2 + seg_len > bytes.len() {
            return false;
        }
        match marker {
            0xdb => seen_dqt = true,
            0xc4 => seen_dht = true,
            0xc0 | 0xc1 | 0xc2 => seen_sof = true,
            0xda => {
                // Start of Scan: sesudah kepala segmen, data entropi
                // berjalan sampai EOI di ujung file.
                if !(seen_dqt && seen_dht && seen_sof) {
                    return false;
                }
                let mut j = marker_at + 2 + seg_len;
                let scan_start = j;
                while j < bytes.len() {
                    if bytes[j] != 0xff {
                        j += 1;
                        continue;
                    }
                    if j + 1 >= bytes.len() {
                        return false;
                    }
                    match bytes[j + 1] {
                        0x00 => j += 2,               // FF ter-stuffing
                        0xd0..=0xd7 => j += 2,        // penanda restart
                        0xff => j += 1,               // FF pengisi
                        0xd9 => {
                            return j > scan_start && j + 2 == bytes.len();
                        }
                        _ => return false,
                    }
                }
                return false; // habis tanpa EOI: terpotong
            }
            _ => {}
        }
        i = marker_at + 2 + seg_len;
    }
}

/// WebP utuh: ukuran RIFF cocok persis dengan panjang file, chunk-chunk
/// (VP8 /VP8L/VP8X dan kawan-kawan) berukuran valid termasuk byte
/// padding ganjil, ada chunk gambar, dan tidak ada sisa/terpotong.
fn webp_whole(bytes: &[u8]) -> bool {
    if bytes.len() < 20 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if riff_size + 8 != bytes.len() {
        return false;
    }
    let mut i = 12usize;
    let mut seen_image = false;
    let mut first = true;
    while i < bytes.len() {
        if i + 8 > bytes.len() {
            return false;
        }
        let kind = &bytes[i..i + 4];
        let len = u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize;
        let data_start = i + 8;
        let Some(data_end) = data_start.checked_add(len) else {
            return false;
        };
        let padded_end = data_end + (len % 2);
        if padded_end > bytes.len() {
            return false;
        }
        if first && !matches!(kind, b"VP8 " | b"VP8L" | b"VP8X") {
            return false;
        }
        first = false;
        match kind {
            b"VP8 " => {
                // Kepala frame lossy: tag 3 byte + magic 9d 01 2a.
                if len < 10 || bytes[data_start + 3..data_start + 6] != [0x9d, 0x01, 0x2a] {
                    return false;
                }
                seen_image = true;
            }
            b"VP8L" => {
                if len < 5 || bytes[data_start] != 0x2f {
                    return false;
                }
                seen_image = true;
            }
            b"VP8X" => {
                if len != 10 {
                    return false;
                }
            }
            b"ANMF" => {
                // Frame animasi memuat sub-chunk gambar di dalamnya.
                if len < 16 {
                    return false;
                }
                seen_image = true;
            }
            _ => {}
        }
        i = padded_end;
    }
    i == bytes.len() && seen_image
}

/// Isi file harus cocok dengan tipe yang diklaim dan strukturnya utuh
/// sampai akhir file, bukan sekadar nama/ekstensi atau awalan data URI.
fn file_magic_ok(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        "image/png" => png_whole(bytes),
        "image/jpeg" => jpeg_whole(bytes),
        "image/webp" => webp_whole(bytes),
        // PDF sungguhan: kepala "%PDF-<digit>.<digit>" dan penanda %%EOF
        // di dekat akhir file.
        "application/pdf" => {
            bytes.len() > 32
                && bytes.starts_with(b"%PDF-")
                && bytes[5].is_ascii_digit()
                && bytes[6] == b'.'
                && bytes[7].is_ascii_digit()
                && bytes[bytes.len().saturating_sub(1024)..]
                    .windows(5)
                    .any(|w| w == b"%%EOF")
        }
        _ => false,
    }
}

/// Bukti/foto harus gambar sungguhan: awalan data URI harus cocok dengan
/// magic bytes isinya, dan ukuran hasil decode dibatasi.
fn valid_image_data(data: &str) -> bool {
    let (mime, b64) = match data.split_once(";base64,") {
        Some((m, b)) => (m, b),
        None => return false,
    };
    if b64.len() > MAX_IMAGE_BYTES * 4 / 3 + 1024 {
        return false;
    }
    let bytes = match decode_base64(b64) {
        Some(b) if !b.is_empty() && b.len() <= MAX_IMAGE_BYTES => b,
        _ => return false,
    };
    let mime = mime.strip_prefix("data:").unwrap_or(mime);
    file_magic_ok(mime, &bytes) && image_dimensions(mime, &bytes).is_some()
}

/// Foto profil: JPG, PNG, atau WebP sungguhan, maksimal 1 MB.
/// Isi file diperiksa (magic bytes dan dimensi gambarnya), bukan hanya
/// nama file atau awalan data URI.
const MAX_AVATAR_BYTES: usize = 1024 * 1024;
const AVATAR_INVALID_MSG: &str =
    "Foto profil harus berupa gambar JPG, PNG, atau WebP yang valid.";
const AVATAR_TOO_LARGE_MSG: &str = "Foto profil terlalu besar. Maksimal 1 MB.";

/// Dimensi gambar dari kepalanya; None bila struktur kepalanya tidak masuk
/// akal (file rusak atau hanya meniru magic bytes).
fn image_dimensions(mime: &str, bytes: &[u8]) -> Option<(u32, u32)> {
    let sane = |(w, h): (u32, u32)| {
        if (1..=8000).contains(&w) && (1..=8000).contains(&h) {
            Some((w, h))
        } else {
            None
        }
    };
    match mime {
        "image/png" => {
            // IHDR: lebar dan tinggi big-endian setelah tanda tangan,
            // panjang chunk, dan nama chunk "IHDR".
            if bytes.len() < 24 {
                return None;
            }
            let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
            let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
            sane((w, h))
        }
        "image/jpeg" => {
            // Telusuri segmen sampai penanda Start of Frame (SOF0/1/2).
            let mut i = 2usize;
            while i + 9 < bytes.len() {
                if bytes[i] != 0xff {
                    return None;
                }
                let marker = bytes[i + 1];
                if marker == 0xd9 || marker == 0xda {
                    return None;
                }
                if (0xd0..=0xd8).contains(&marker) || marker == 0x01 {
                    i += 2;
                    continue;
                }
                let seg_len =
                    u16::from_be_bytes(bytes[i + 2..i + 4].try_into().ok()?) as usize;
                if seg_len < 2 || i + 2 + seg_len > bytes.len() {
                    return None;
                }
                if matches!(marker, 0xc0 | 0xc1 | 0xc2) {
                    let h = u16::from_be_bytes(bytes[i + 5..i + 7].try_into().ok()?) as u32;
                    let w = u16::from_be_bytes(bytes[i + 7..i + 9].try_into().ok()?) as u32;
                    return sane((w, h));
                }
                i += 2 + seg_len;
            }
            None
        }
        "image/webp" => {
            if bytes.len() < 30 {
                return None;
            }
            match &bytes[12..16] {
                b"VP8X" => {
                    let w = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
                    let h = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
                    sane((w, h))
                }
                b"VP8L" => {
                    if bytes[20] != 0x2f {
                        return None;
                    }
                    let bits = u32::from_le_bytes(bytes[21..25].try_into().ok()?);
                    sane(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
                }
                b"VP8 " => {
                    // Kepala frame lossy: tag 3 byte, magic 9d 01 2a,
                    // lalu lebar/tinggi 14 bit.
                    if bytes[23..26] != [0x9d, 0x01, 0x2a] {
                        return None;
                    }
                    let w = (u16::from_le_bytes(bytes[26..28].try_into().ok()?) & 0x3fff) as u32;
                    let h = (u16::from_le_bytes(bytes[28..30].try_into().ok()?) & 0x3fff) as u32;
                    sane((w, h))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Urai dan validasi foto profil dari data URI; kembalikan data URI baku
/// (mime mengikuti isi file yang terverifikasi).
fn parse_avatar_data(data: &str) -> ApiResult<String> {
    let (mime, b64) = data
        .trim()
        .split_once(";base64,")
        .and_then(|(m, b)| m.strip_prefix("data:").map(|mime| (mime, b)))
        .ok_or_else(|| bad(AVATAR_INVALID_MSG))?;
    if !matches!(mime, "image/jpeg" | "image/png" | "image/webp") {
        return Err(bad(AVATAR_INVALID_MSG));
    }
    if b64.len() > MAX_AVATAR_BYTES * 4 / 3 + 1024 {
        return Err(bad(AVATAR_TOO_LARGE_MSG));
    }
    let bytes = decode_base64(b64).ok_or_else(|| bad(AVATAR_INVALID_MSG))?;
    if bytes.len() > MAX_AVATAR_BYTES {
        return Err(bad(AVATAR_TOO_LARGE_MSG));
    }
    if bytes.is_empty()
        || !file_magic_ok(mime, &bytes)
        || image_dimensions(mime, &bytes).is_none()
    {
        return Err(bad(AVATAR_INVALID_MSG));
    }
    Ok(format!("data:{mime};base64,{}", b64.trim()))
}

/// Lampiran bukti laporan: satu foto/file opsional per laporan.
const MAX_REPORT_ATTACHMENT_BYTES: usize = 5 * 1024 * 1024;
const ATTACHMENT_INVALID_MSG: &str =
    "Lampiran harus berupa foto JPG, PNG, WebP, atau file PDF yang valid.";
const ATTACHMENT_TOO_LARGE_MSG: &str = "Lampiran terlalu besar. Maksimal 5 MB.";

struct ReportAttachment {
    name: String,
    mime: String,
    bytes: Vec<u8>,
}

/// Nama file asli ditampilkan apa adanya sebisa mungkin, tetapi jalur
/// folder, karakter kontrol, dan karakter berbahaya dibuang, panjangnya
/// dibatasi, dan ekstensinya disesuaikan dengan isi file yang terverifikasi.
fn sanitize_attachment_name(raw: Option<&str>, mime: &str) -> String {
    let ext = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => "pdf",
    };
    let base = raw
        .unwrap_or("")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '"' | '<' | '>' | ':' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect::<String>();
    let base = base.trim().trim_matches('.').trim().to_string();
    let (stem, has_ext) = match base.rsplit_once('.') {
        Some((stem, old_ext)) if !stem.trim().is_empty() && !old_ext.is_empty() => {
            let old_ext = old_ext.to_lowercase();
            let matches = old_ext == ext || (ext == "jpg" && old_ext == "jpeg");
            if matches {
                (base.clone(), true)
            } else {
                (stem.trim_end().to_string(), false)
            }
        }
        _ => (base, false),
    };
    let stem = if stem.trim().is_empty() {
        "lampiran-bukti".to_string()
    } else {
        stem
    };
    if has_ext {
        stem.chars().take(120).collect()
    } else {
        let keep = 120usize.saturating_sub(ext.len() + 1);
        format!("{}.{}", stem.chars().take(keep).collect::<String>().trim_end(), ext)
    }
}

/// Urai lampiran opsional dari data URI. Kosong berarti tanpa lampiran.
fn parse_report_attachment(
    data: Option<&str>,
    name: Option<&str>,
) -> ApiResult<Option<ReportAttachment>> {
    let Some(data) = data.map(str::trim).filter(|d| !d.is_empty()) else {
        return Ok(None);
    };
    let (mime, b64) = data
        .split_once(";base64,")
        .and_then(|(m, b)| m.strip_prefix("data:").map(|mime| (mime, b)))
        .ok_or_else(|| bad(ATTACHMENT_INVALID_MSG))?;
    if !matches!(mime, "image/jpeg" | "image/png" | "image/webp" | "application/pdf") {
        return Err(bad(ATTACHMENT_INVALID_MSG));
    }
    if b64.len() > MAX_REPORT_ATTACHMENT_BYTES * 4 / 3 + 1024 {
        return Err(bad(ATTACHMENT_TOO_LARGE_MSG));
    }
    let bytes = decode_base64(b64).ok_or_else(|| bad(ATTACHMENT_INVALID_MSG))?;
    if bytes.len() > MAX_REPORT_ATTACHMENT_BYTES {
        return Err(bad(ATTACHMENT_TOO_LARGE_MSG));
    }
    if bytes.is_empty()
        || !file_magic_ok(mime, &bytes)
        || (mime.starts_with("image/") && image_dimensions(mime, &bytes).is_none())
    {
        return Err(bad(ATTACHMENT_INVALID_MSG));
    }
    Ok(Some(ReportAttachment {
        name: sanitize_attachment_name(name, mime),
        mime: mime.to_string(),
        bytes,
    }))
}

/// Lampiran hanya untuk pemilik laporan dan admin. Bendahara hanya bila
/// ia sendiri pemilik laporannya; warga lain selalu ditolak.
fn can_access_report_attachment(user: &User, owner_id: Option<i64>) -> bool {
    user.role == "admin" || owner_id == Some(user.id)
}

/// Nilai Content-Disposition yang aman untuk nama file Unicode apa pun.
fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '_' })
        .collect();
    let mut encoded = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("inline; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

// ---------- Auth ----------

#[derive(Deserialize)]
struct LoginInput {
    username: String,
    password: String,
}

async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(input): Json<LoginInput>,
) -> ApiResult<Json<Value>> {
    let username = clean(&input.username).to_lowercase();
    // Kunci per IP + akun: penebak dari IP lain tidak mengunci admin.
    let key = attempt_key("login", &addr, &username);
    let db = lock_db(&state);
    if let Some(minutes) = login_lock_remaining(&db, &key) {
        return Err(err(
            StatusCode::TOO_MANY_REQUESTS,
            &format!("Terlalu banyak percobaan masuk yang gagal. Coba lagi dalam {minutes} menit."),
        ));
    }
    let user = db
        .query_row(
            &format!("{USER_SELECT} WHERE u.username = ?1"),
            params![username],
            user_from_row,
        )
        .optional()
        .map_err(db_err)?;
    let Some(user) = user else {
        record_login_failure(&db, &key);
        return Err(err(StatusCode::UNAUTHORIZED, "Nama pengguna atau kata sandi salah."));
    };
    let hash: String = db
        .query_row("SELECT password_hash FROM users WHERE id = ?1", params![user.id], |r| r.get(0))
        .map_err(db_err)?;
    if !verify_password(&input.password, &hash) {
        record_login_failure(&db, &key);
        return Err(err(StatusCode::UNAUTHORIZED, "Nama pengguna atau kata sandi salah."));
    }
    if !user.active {
        return Err(err(StatusCode::FORBIDDEN, "Akun ini dinonaktifkan. Hubungi admin pengelola."));
    }
    clear_login_failures(&db, &key);
    // Admin tunggal: buat kode pemulihan sekali pakai saat pertama masuk
    // (belum pernah punya kode), tampilkan sekali untuk disimpan admin.
    let mut recovery_code: Option<String> = None;
    if user.role == "admin" {
        let existing: Option<String> = db
            .query_row("SELECT recovery_code_hash FROM users WHERE id = ?1", params![user.id], |r| r.get(0))
            .map_err(db_err)?;
        if existing.is_none() {
            let code = new_recovery_code();
            db.execute(
                "UPDATE users SET recovery_code_hash = ?1 WHERE id = ?2",
                params![token_hash(&normalize_code(&code)), user.id],
            )
            .map_err(db_err)?;
            recovery_code = Some(code);
        }
    }
    let token = new_token();
    let expires = (Local::now() + Duration::days(7))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    db.execute(
        "INSERT INTO sessions (token_hash, user_id, expires_at, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![token_hash(&token), user.id, expires, now_str()],
    )
    .map_err(db_err)?;
    Ok(Json(json!({ "token": token, "user": user, "recovery_code": recovery_code })))
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    if let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
    {
        let db = lock_db(&state);
        let _ = db.execute(
            "DELETE FROM sessions WHERE token_hash = ?1",
            params![token_hash(token)],
        );
    }
    Ok(Json(json!({ "ok": true })))
}

async fn me(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let user = auth_user_relaxed(&state, &headers)?;
    Ok(Json(json!({ "user": user })))
}

// ---------- Dashboard ----------

// Seri iuran 6 bulan terakhir (termasuk bulan berjalan) untuk grafik
// dashboard: target tagihan, terkumpul (lunas), dan tunggakan
// (belum/menunggu) per periode. Bila house_id terisi (peran warga),
// hanya tagihan rumah itu yang dihitung; admin/bendahara melihat
// seluruh lingkungan. Bulan tanpa tagihan tetap muncul bernilai 0
// agar sumbu grafik tidak melompat.
fn monthly_bills_series(db: &Connection, house_id: Option<i64>) -> Vec<Value> {
    let now = today();
    let mut periods: Vec<String> = Vec::new();
    for back in (0..6).rev() {
        let total_months = now.year() * 12 + (now.month() as i32 - 1) - back;
        periods.push(format!(
            "{:04}-{:02}",
            total_months.div_euclid(12),
            total_months.rem_euclid(12) + 1
        ));
    }
    periods
        .iter()
        .map(|period| {
            let scope = "AND (?2 IS NULL OR house_id = ?2)";
            let billed = sum_i64(
                db,
                &format!("SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE period = ?1 {scope}"),
                &[period as &dyn rusqlite::ToSql, &house_id as &dyn rusqlite::ToSql],
            );
            let collected = sum_i64(
                db,
                &format!(
                    "SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE period = ?1 AND status = 'lunas' {scope}"
                ),
                &[period as &dyn rusqlite::ToSql, &house_id as &dyn rusqlite::ToSql],
            );
            let arrears = sum_i64(
                db,
                &format!(
                    "SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE period = ?1 AND status IN ('belum','menunggu') {scope}"
                ),
                &[period as &dyn rusqlite::ToSql, &house_id as &dyn rusqlite::ToSql],
            );
            let bill_count: i64 = db
                .query_row(
                    &format!("SELECT COUNT(*) FROM bills WHERE period = ?1 {scope}"),
                    params![period, house_id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let paid_count: i64 = db
                .query_row(
                    &format!(
                        "SELECT COUNT(*) FROM bills WHERE period = ?1 AND status = 'lunas' {scope}"
                    ),
                    params![period, house_id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            json!({
                "period": period,
                "billed": billed,
                "collected": collected,
                "arrears": arrears,
                "bill_count": bill_count,
                "paid_count": paid_count,
                "arrears_count": bill_count - paid_count
            })
        })
        .collect()
}

// Periode tunggakan tertua dan jumlah rumah yang masih menunggak,
// dengan cakupan peran yang sama seperti seri bulanan di atas.
fn arrears_meta(db: &Connection, house_id: Option<i64>) -> (Option<String>, i64) {
    let oldest: Option<String> = db
        .query_row(
            "SELECT MIN(period) FROM bills WHERE status IN ('belum','menunggu') AND (?1 IS NULL OR house_id = ?1)",
            params![house_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    let houses: i64 = db
        .query_row(
            "SELECT COUNT(DISTINCT house_id) FROM bills WHERE status IN ('belum','menunggu') AND (?1 IS NULL OR house_id = ?1)",
            params![house_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    (oldest, houses)
}

async fn dashboard(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let db = lock_db(&state);
    let period = current_period();
    let count = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> i64 {
        db.query_row(sql, p, |r| r.get(0)).unwrap_or(0)
    };

    if user.role == "warga" {
        let house_id = user.house_id.unwrap_or(-1);
        let unpaid: i64 = count(
            "SELECT COUNT(*) FROM bills WHERE house_id = ?1 AND status IN ('belum','menunggu')",
            &[&house_id],
        );
        let unpaid_amount: i64 = sum_i64(
            &db,
            "SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE house_id = ?1 AND status IN ('belum','menunggu')",
            &[&house_id],
        );
        let my_reports: i64 = count(
            "SELECT COUNT(*) FROM reports WHERE user_id = ?1 AND status != 'selesai'",
            &[&user.id],
        );
        let announcements: i64 = count("SELECT COUNT(*) FROM announcements", &[]);
        // Warga hanya melihat seri iuran dan tunggakan rumahnya sendiri.
        let monthly = monthly_bills_series(&db, Some(house_id));
        let (arrears_oldest_period, arrears_houses) = arrears_meta(&db, Some(house_id));
        return Ok(Json(json!({
            "role": user.role,
            "period": period,
            "house_label": user.house_label,
            "unpaid_bills": unpaid,
            "unpaid_amount": unpaid_amount,
            "arrears_count": unpaid,
            "arrears_amount": unpaid_amount,
            "arrears_oldest_period": arrears_oldest_period,
            "arrears_houses": arrears_houses,
            "monthly": monthly,
            "open_reports": my_reports,
            "announcements": announcements
        })));
    }

    let total_houses: i64 = count("SELECT COUNT(*) FROM houses", &[]);
    let occupied: i64 = count("SELECT COUNT(*) FROM houses WHERE status = 'dihuni'", &[]);
    let residents: i64 = count("SELECT COUNT(*) FROM residents", &[]);
    let collected: i64 = sum_i64(
        &db,
        "SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE period = ?1 AND status = 'lunas'",
        &[&period],
    );
    let billed: i64 = sum_i64(
        &db,
        "SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE period = ?1",
        &[&period],
    );
    let arrears_count: i64 = count("SELECT COUNT(*) FROM bills WHERE status IN ('belum','menunggu')", &[]);
    let arrears_amount: i64 = sum_i64(
        &db,
        "SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE status IN ('belum','menunggu')",
        &[],
    );
    // Bendahara hanya menghitung laporan miliknya dan kategori iuran.
    let open_reports: i64 = if user.role == "bendahara" {
        count(
            "SELECT COUNT(*) FROM reports WHERE status != 'selesai' AND (user_id = ?1 OR lower(category) = 'iuran')",
            &[&user.id],
        )
    } else {
        count(
            "SELECT COUNT(*) FROM reports WHERE status != 'selesai'",
            &[],
        )
    };
    let monthly = monthly_bills_series(&db, None);
    let (arrears_oldest_period, arrears_houses) = arrears_meta(&db, None);
    Ok(Json(json!({
        "role": user.role,
        "period": period,
        "monthly": monthly,
        "arrears_oldest_period": arrears_oldest_period,
        "arrears_houses": arrears_houses,
        "total_houses": total_houses,
        "occupied_houses": occupied,
        "empty_houses": total_houses - occupied,
        "total_residents": residents,
        "collected_this_month": collected,
        "billed_this_month": billed,
        "arrears_count": arrears_count,
        "arrears_amount": arrears_amount,
        "open_reports": open_reports
    })))
}

// ---------- Rumah ----------

fn house_json(row: &Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, i64>(0)?,
        "block": row.get::<_, String>(1)?,
        "number": row.get::<_, String>(2)?,
        "status": row.get::<_, String>(3)?,
        "notes": row.get::<_, String>(4)?,
        "resident_count": row.get::<_, i64>(5)?,
        "resident_names": row.get::<_, Option<String>>(6)?,
        "photo_data": row.get::<_, Option<String>>(7).unwrap_or(None)
    }))
}

const HOUSE_SELECT: &str = "SELECT h.id, h.block, h.number, h.status, h.notes, \
    (SELECT COUNT(*) FROM residents r WHERE r.house_id = h.id), \
    (SELECT GROUP_CONCAT(r.name, ', ') FROM residents r WHERE r.house_id = h.id), h.photo_data \
    FROM houses h";

async fn list_houses(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let (page, per_page) = page_params(&q);
    let search = like_pattern(&q.get("q").cloned().unwrap_or_default());
    let db = lock_db(&state);

    let (where_sql, own_id) = if user.role == "warga" {
        ("WHERE h.id = ?2 AND (h.block LIKE ?1 ESCAPE '\\' OR h.number LIKE ?1 ESCAPE '\\' OR ('Blok ' || h.block || ' No. ' || h.number) LIKE ?1 ESCAPE '\\')", user.house_id.unwrap_or(-1))
    } else {
        ("WHERE (h.block LIKE ?1 ESCAPE '\\' OR h.number LIKE ?1 ESCAPE '\\' OR h.status LIKE ?1 ESCAPE '\\' OR ('Blok ' || h.block || ' No. ' || h.number) LIKE ?1 ESCAPE '\\')", -1)
    };
    let total: i64 = if user.role == "warga" {
        db.query_row(
            &format!("SELECT COUNT(*) FROM houses h {where_sql}"),
            params![search, own_id],
            |r| r.get(0),
        )
    } else {
        db.query_row(
            &format!("SELECT COUNT(*) FROM houses h {where_sql}"),
            params![search],
            |r| r.get(0),
        )
    }
    .map_err(db_err)?;

    let offset = page_offset(page, per_page);
    let mut stmt = db
        .prepare(&format!(
            "{HOUSE_SELECT} {where_sql} ORDER BY h.block, CAST(h.number AS INTEGER), h.number LIMIT ?{} OFFSET ?{}",
            if user.role == "warga" { 3 } else { 2 },
            if user.role == "warga" { 4 } else { 3 }
        ))
        .map_err(db_err)?;
    let rows = if user.role == "warga" {
        stmt.query_map(params![search, own_id, per_page, offset], house_json)
    } else {
        stmt.query_map(params![search, per_page, offset], house_json)
    }
    .map_err(db_err)?;
    let items: Vec<Value> = rows.filter_map(|r| r.ok()).collect();
    Ok(Json(paged(items, total, page, per_page)))
}

#[derive(Deserialize)]
struct HouseInput {
    block: String,
    number: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    notes: String,
}

/// Blok dibakukan huruf besar: "c" dan "C" adalah blok yang sama.
/// Nomor murni angka dibakukan tanpa nol di depan ("01" = "1").
fn normalize_block(block: &str) -> String {
    clean(block).to_uppercase()
}
fn normalize_number(number: &str) -> String {
    let n = clean(number);
    if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
        let stripped = n.trim_start_matches('0');
        if stripped.is_empty() { "0".to_string() } else { stripped.to_string() }
    } else {
        n.to_uppercase()
    }
}

fn validate_house(input: &HouseInput) -> ApiResult<()> {
    if clean(&input.block).is_empty() || clean(&input.number).is_empty() {
        return Err(bad("Blok dan nomor rumah wajib diisi."));
    }
    check_len("Blok", &input.block, 10)?;
    check_len("Nomor rumah", &input.number, 10)?;
    check_len("Catatan", &input.notes, 500)?;
    if !input.status.is_empty() && !["dihuni", "kosong"].contains(&input.status.as_str()) {
        return Err(bad("Status rumah harus dihuni atau kosong."));
    }
    Ok(())
}

/// Rumah lain dengan blok+nomor yang sama sesudah pembakuan (c = C).
fn house_duplicate(db: &Connection, block: &str, number: &str, except_id: i64) -> bool {
    db.query_row(
        "SELECT COUNT(*) FROM houses WHERE upper(block) = ?1 AND upper(number) = ?2 AND id != ?3",
        params![block, number, except_id],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
        > 0
}

/// Semua rumah untuk dropdown pilihan, tanpa batas pagination 100.
/// Warga hanya melihat rumahnya sendiri.
async fn list_house_options(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let own = if user.role == "warga" { user.house_id.unwrap_or(-1) } else { -1 };
    let db = lock_db(&state);
    let mut stmt = db
        .prepare(
            "SELECT id, block, number, status FROM houses WHERE (?1 = -1 OR id = ?1) \
             ORDER BY upper(block), CAST(number AS INTEGER), number",
        )
        .map_err(db_err)?;
    let items: Vec<Value> = stmt
        .query_map(params![own], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "block": r.get::<_, String>(1)?,
                "number": r.get::<_, String>(2)?,
                "status": r.get::<_, String>(3)?
            }))
        })
        .map_err(db_err)?
        .filter_map(|r| r.ok())
        .collect();
    Ok(Json(json!({ "items": items, "total": items.len() })))
}

async fn create_house(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<HouseInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    validate_house(&input)?;
    let block = normalize_block(&input.block);
    let number = normalize_number(&input.number);
    let db = lock_db(&state);
    if house_duplicate(&db, &block, &number, -1) {
        return Err(bad("Rumah dengan blok dan nomor itu sudah ada."));
    }
    // Rumah baru belum punya penghuni, jadi statusnya selalu kosong.
    // Status berubah otomatis mengikuti penghuni.
    db.execute(
        "INSERT INTO houses (block, number, status, notes) VALUES (?1, ?2, 'kosong', ?3)",
        params![block, number, clean(&input.notes)],
    )
    .map_err(|_| bad("Rumah dengan blok dan nomor itu sudah ada."))?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

async fn update_house(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<HouseInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    validate_house(&input)?;
    let block = normalize_block(&input.block);
    let number = normalize_number(&input.number);
    let db = lock_db(&state);
    if house_duplicate(&db, &block, &number, id) {
        return Err(bad("Rumah dengan blok dan nomor itu sudah ada."));
    }
    let changed = db
        .execute(
            "UPDATE houses SET block = ?1, number = ?2, notes = ?3 WHERE id = ?4",
            params![block, number, clean(&input.notes), id],
        )
        .map_err(|_| bad("Rumah dengan blok dan nomor itu sudah ada."))?;
    if changed == 0 {
        return Err(not_found());
    }
    sync_house_status(&db, id);
    Ok(Json(json!({ "ok": true })))
}

async fn delete_house(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    let db = lock_db(&state);
    let exists: i64 = db
        .query_row("SELECT COUNT(*) FROM houses WHERE id = ?1", params![id], |r| r.get(0))
        .map_err(db_err)?;
    if exists == 0 {
        return Err(not_found());
    }
    // Tolak bila masih ada data terkait, agar tidak ada data yatim.
    let checks: [(&str, &str); 7] = [
        ("residents", "penghuni"),
        ("bills", "riwayat tagihan iuran"),
        ("vehicles", "kendaraan terdaftar"),
        ("guests", "catatan tamu"),
        ("users", "akun warga"),
        ("reports", "laporan warga"),
        ("bookings", "pemesanan fasilitas"),
    ];
    let mut blockers: Vec<String> = Vec::new();
    for (table, label) in checks {
        let n: i64 = db
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE house_id = ?1"),
                params![id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if n > 0 {
            blockers.push(format!("{n} {label}"));
        }
    }
    if !blockers.is_empty() {
        return Err(bad(&format!(
            "Rumah tidak bisa dihapus karena masih terkait dengan {}. Hapus atau pindahkan data terkait itu dulu.",
            blockers.join(", ")
        )));
    }
    db.execute("DELETE FROM houses WHERE id = ?1", params![id])
        .map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

// ---------- Penghuni ----------

fn resident_json(row: &Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, i64>(0)?,
        "name": row.get::<_, String>(1)?,
        "house_id": row.get::<_, i64>(2)?,
        "house_label": row.get::<_, String>(3)?,
        "phone": row.get::<_, String>(4)?,
        "status": row.get::<_, String>(5)?
    }))
}

const RESIDENT_SELECT: &str = "SELECT r.id, r.name, r.house_id, \
    'Blok ' || h.block || ' No. ' || h.number, r.phone, r.status \
    FROM residents r JOIN houses h ON h.id = r.house_id";

async fn list_residents(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let (page, per_page) = page_params(&q);
    let search = like_pattern(&q.get("q").cloned().unwrap_or_default());
    let db = lock_db(&state);
    let offset = page_offset(page, per_page);

    let (total, items) = if user.role == "warga" {
        let own = user.house_id.unwrap_or(-1);
        let total: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM residents r JOIN houses h ON h.id = r.house_id \
                 WHERE r.house_id = ?2 AND (r.name LIKE ?1 ESCAPE '\\' OR r.phone LIKE ?1 ESCAPE '\\')",
                params![search, own],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let mut stmt = db
            .prepare(&format!(
                "{RESIDENT_SELECT} WHERE r.house_id = ?2 AND (r.name LIKE ?1 ESCAPE '\\' OR r.phone LIKE ?1 ESCAPE '\\') \
                 ORDER BY r.name LIMIT ?3 OFFSET ?4"
            ))
            .map_err(db_err)?;
        let items: Vec<Value> = stmt
            .query_map(params![search, own, per_page, offset], resident_json)
            .map_err(db_err)?
            .filter_map(|r| r.ok())
            .collect();
        (total, items)
    } else {
        let total: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM residents r JOIN houses h ON h.id = r.house_id \
                 WHERE (r.name LIKE ?1 ESCAPE '\\' OR r.phone LIKE ?1 ESCAPE '\\' OR h.block LIKE ?1 ESCAPE '\\' OR h.number LIKE ?1 ESCAPE '\\' OR ('Blok ' || h.block || ' No. ' || h.number) LIKE ?1 ESCAPE '\\')",
                params![search],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let mut stmt = db
            .prepare(&format!(
                "{RESIDENT_SELECT} WHERE (r.name LIKE ?1 ESCAPE '\\' OR r.phone LIKE ?1 ESCAPE '\\' OR h.block LIKE ?1 ESCAPE '\\' OR h.number LIKE ?1 ESCAPE '\\' OR ('Blok ' || h.block || ' No. ' || h.number) LIKE ?1 ESCAPE '\\') \
                 ORDER BY h.block, CAST(h.number AS INTEGER), r.name LIMIT ?2 OFFSET ?3"
            ))
            .map_err(db_err)?;
        let items: Vec<Value> = stmt
            .query_map(params![search, per_page, offset], resident_json)
            .map_err(db_err)?
            .filter_map(|r| r.ok())
            .collect();
        (total, items)
    };
    Ok(Json(paged(items, total, page, per_page)))
}

#[derive(Deserialize)]
struct ResidentInput {
    name: String,
    house_id: i64,
    #[serde(default)]
    phone: String,
    status: String,
}

fn validate_resident(input: &ResidentInput) -> ApiResult<()> {
    if clean(&input.name).is_empty() {
        return Err(bad("Nama penghuni wajib diisi."));
    }
    check_len("Nama penghuni", &input.name, 100)?;
    check_len("Telepon", &input.phone, 20)?;
    if !["pemilik", "penyewa"].contains(&input.status.as_str()) {
        return Err(bad("Status penghuni harus pemilik atau penyewa."));
    }
    Ok(())
}

/// Nama yang dibakukan untuk deteksi penghuni dobel di rumah yang sama.
fn normalize_person_name(name: &str) -> String {
    clean(name).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}
fn resident_duplicate(db: &Connection, house_id: i64, name: &str, except_id: i64) -> bool {
    let target = normalize_person_name(name);
    let mut stmt = match db.prepare("SELECT id, name FROM residents WHERE house_id = ?1") {
        Ok(s) => s,
        Err(_) => return false,
    };
    let rows: Vec<(i64, String)> = stmt
        .query_map(params![house_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default();
    rows.iter().any(|(id, n)| *id != except_id && normalize_person_name(n) == target)
}

async fn create_resident(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<ResidentInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    validate_resident(&input)?;
    let db = lock_db(&state);
    let house_exists: bool = db
        .query_row("SELECT EXISTS(SELECT 1 FROM houses WHERE id = ?1)", params![input.house_id], |r| r.get(0))
        .map_err(db_err)?;
    if !house_exists {
        return Err(bad("Rumah yang dipilih tidak ditemukan."));
    }
    if resident_duplicate(&db, input.house_id, &input.name, -1) {
        return Err(bad("Penghuni dengan nama itu sudah tercatat di rumah tersebut."));
    }
    db.execute(
        "INSERT INTO residents (name, house_id, phone, status) VALUES (?1, ?2, ?3, ?4)",
        params![clean(&input.name), input.house_id, clean(&input.phone), input.status],
    )
    .map_err(db_err)?;
    let id = db.last_insert_rowid();
    sync_house_status(&db, input.house_id);
    Ok(Json(json!({ "id": id })))
}

async fn update_resident(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<ResidentInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    validate_resident(&input)?;
    let db = lock_db(&state);
    let old_house: Option<i64> = db
        .query_row("SELECT house_id FROM residents WHERE id = ?1", params![id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    let Some(old_house) = old_house else {
        return Err(not_found());
    };
    if resident_duplicate(&db, input.house_id, &input.name, id) {
        return Err(bad("Penghuni dengan nama itu sudah tercatat di rumah tersebut."));
    }
    db.execute(
        "UPDATE residents SET name = ?1, house_id = ?2, phone = ?3, status = ?4 WHERE id = ?5",
        params![clean(&input.name), input.house_id, clean(&input.phone), input.status, id],
    )
    .map_err(|_| bad("Rumah yang dipilih tidak ditemukan."))?;
    sync_house_status(&db, old_house);
    sync_house_status(&db, input.house_id);
    Ok(Json(json!({ "ok": true })))
}

async fn delete_resident(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    let db = lock_db(&state);
    let house_id: Option<i64> = db
        .query_row("SELECT house_id FROM residents WHERE id = ?1", params![id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    let Some(house_id) = house_id else {
        return Err(not_found());
    };
    db.execute("DELETE FROM residents WHERE id = ?1", params![id])
        .map_err(db_err)?;
    sync_house_status(&db, house_id);
    Ok(Json(json!({ "ok": true })))
}

// ---------- Iuran ----------

fn bill_json(row: &Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, i64>(0)?,
        "house_id": row.get::<_, i64>(1)?,
        "house_label": row.get::<_, String>(2)?,
        "period": row.get::<_, String>(3)?,
        "amount": row.get::<_, i64>(4)?,
        "status": row.get::<_, String>(5)?,
        "due_date": row.get::<_, String>(6)?,
        "paid_at": row.get::<_, Option<String>>(7)?,
        "payment_method": row.get::<_, Option<String>>(8)?,
        "notes": row.get::<_, String>(9)?,
        "block": row.get::<_, String>(10).unwrap_or_default(),
        "resident_phone": row.get::<_, Option<String>>(11).unwrap_or(None),
        "resident_name": row.get::<_, Option<String>>(12).unwrap_or(None)
    }))
}

const BILL_SELECT: &str = "SELECT b.id, b.house_id, 'Blok ' || h.block || ' No. ' || h.number, \
    b.period, b.amount, b.status, b.due_date, b.paid_at, b.payment_method, b.notes, h.block, \
    (SELECT phone FROM residents r WHERE r.house_id=h.id AND phone != '' ORDER BY id LIMIT 1), \
    (SELECT name FROM residents r WHERE r.house_id=h.id ORDER BY id LIMIT 1) \
    FROM bills b JOIN houses h ON h.id = b.house_id";

async fn list_bills(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let (page, per_page) = page_params(&q);
    let search = like_pattern(&q.get("q").cloned().unwrap_or_default());
    let period = q.get("period").cloned().unwrap_or_default();
    let status = q.get("status").cloned().unwrap_or_default();
    let block = q.get("block").cloned().unwrap_or_default();
    let own = if user.role == "warga" {
        user.house_id.unwrap_or(-1)
    } else {
        -1
    };
    let db = lock_db(&state);
    let where_sql = "WHERE (?5 = -1 OR b.house_id = ?5) \
        AND (h.block LIKE ?1 ESCAPE '\\' OR h.number LIKE ?1 ESCAPE '\\' OR ('Blok ' || h.block || ' No. ' || h.number) LIKE ?1 ESCAPE '\\') \
        AND (?2 = '' OR b.period = ?2) \
        AND (?3 = '' OR b.status = ?3) AND (?8 = '' OR upper(h.block) = upper(?8))";
    let total: i64 = db
        .query_row(
            &format!("SELECT COUNT(*) FROM bills b JOIN houses h ON h.id = b.house_id {where_sql}"),
            params![search, period, status, 0, own, 0, 0, block],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    let offset = page_offset(page, per_page);
    let mut stmt = db
        .prepare(&format!(
            "{BILL_SELECT} {where_sql} ORDER BY b.period DESC, h.block, CAST(h.number AS INTEGER) LIMIT ?6 OFFSET ?7"
        ))
        .map_err(db_err)?;
    let items: Vec<Value> = stmt
        .query_map(params![search, period, status, 0, own, per_page, offset, block], bill_json)
        .map_err(db_err)?
        .filter_map(|r| r.ok())
        .collect();

    // Ringkasan pemasukan untuk filter yang sama, tanpa pagination.
    // CAST ke REAL agar SUM tidak overflow walau ada nominal lama ekstrem.
    let (billed, collected, unpaid_count, unpaid_amount): (f64, f64, i64, f64) = db
        .query_row(
            &format!(
                "SELECT COALESCE(SUM(CAST(b.amount AS REAL)),0), \
                 COALESCE(SUM(CASE WHEN b.status='lunas' THEN CAST(b.amount AS REAL) ELSE 0 END),0), \
                 COALESCE(SUM(CASE WHEN b.status IN ('belum','menunggu') THEN 1 ELSE 0 END),0), \
                 COALESCE(SUM(CASE WHEN b.status IN ('belum','menunggu') THEN CAST(b.amount AS REAL) ELSE 0 END),0) \
                 FROM bills b JOIN houses h ON h.id = b.house_id {where_sql}"
            ),
            params![search, period, status, 0, own, 0, 0, block],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(db_err)?;
    let clamp_money = |v: f64| {
        if v.is_finite() { v.clamp(i64::MIN as f64, i64::MAX as f64) as i64 } else { 0 }
    };
    let (billed, collected, unpaid_amount) =
        (clamp_money(billed), clamp_money(collected), clamp_money(unpaid_amount));

    // Daftar blok dinamis dari data rumah (warga hanya blok rumahnya).
    let blocks: Vec<String> = {
        let mut stmt = db
            .prepare(
                "SELECT DISTINCT block FROM houses WHERE (?1 = -1 OR id = ?1) ORDER BY upper(block)",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![own], |r| r.get::<_, String>(0))
            .map_err(db_err)?;
        rows.filter_map(|r| r.ok()).collect()
    };
    let mut result = paged(items, total, page, per_page);
    result["blocks"] = json!(blocks);
    result["summary"] = json!({
        "billed": billed,
        "collected": collected,
        "unpaid_count": unpaid_count,
        "unpaid_amount": unpaid_amount
    });
    Ok(Json(result))
}

#[derive(Deserialize)]
struct GenerateBillsInput {
    period: String,
    amount: i64,
    #[serde(default)]
    due_date: String,
}

fn valid_period(period: &str) -> bool {
    valid_period_strict(period)
}

fn resolve_due_date(period: &str, due_date: &str) -> ApiResult<String> {
    if clean(due_date).is_empty() {
        Ok(format!("{period}-10"))
    } else if parse_date(due_date).is_some() {
        Ok(clean(due_date))
    } else {
        Err(bad("Tanggal jatuh tempo tidak valid. Gunakan tanggal sungguhan, contoh 2026-12-10."))
    }
}

async fn generate_bills(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<GenerateBillsInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin", "bendahara"])?;
    if !valid_period(&input.period) {
        return Err(bad("Periode harus dalam format tahun-bulan, contoh 2026-12."));
    }
    if !valid_amount(input.amount) {
        return Err(amount_error());
    }
    let due_date = resolve_due_date(&input.period, &input.due_date)?;
    let db = lock_db(&state);
    // Rumah dihuni yang belum punya tagihan periode ini: hanya mereka
    // yang benar-benar mendapat tagihan baru, jadi hanya mereka yang
    // dinotifikasi. Rumah yang tagihannya sudah ada (dan sudah pernah
    // dinotifikasi) tidak menerima notifikasi dobel.
    let new_house_ids: Vec<i64> = {
        let mut stmt = db
            .prepare(
                "SELECT h.id FROM houses h WHERE h.status = 'dihuni' \
                 AND NOT EXISTS (SELECT 1 FROM bills b WHERE b.house_id = h.id AND b.period = ?1)",
            )
            .map_err(db_err)?;
        let ids = stmt
            .query_map(params![input.period], |r| r.get(0))
            .map_err(db_err)?
            .filter_map(|r| r.ok())
            .collect();
        ids
    };
    let created = db
        .execute(
            "INSERT OR IGNORE INTO bills (house_id, period, amount, status, due_date, notes) \
             SELECT id, ?1, ?2, 'belum', ?3, '' FROM houses WHERE status = 'dihuni'",
            params![input.period, input.amount, due_date],
        )
        .map_err(db_err)?;
    if created > 0 {
        for house_id in new_house_ids {
            notify_house(&db, house_id, "tagihan", "Tagihan iuran baru", &format!("Tagihan iuran periode {} sebesar Rp{} sudah diterbitkan.", input.period, input.amount));
        }
    }
    Ok(Json(json!({
        "created": created,
        "message": format!("{created} tagihan baru dibuat untuk periode {}. Rumah yang sudah punya tagihan periode ini dilewati.", input.period)
    })))
}

#[derive(Deserialize)]
struct BillInput {
    house_id: i64,
    period: String,
    amount: i64,
    #[serde(default)]
    due_date: String,
    #[serde(default)]
    notes: String,
}

async fn create_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<BillInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin", "bendahara"])?;
    if !valid_period(&input.period) {
        return Err(bad("Periode atau nominal iuran tidak valid."));
    }
    if !valid_amount(input.amount) {
        return Err(amount_error());
    }
    check_len("Catatan tagihan", &input.notes, 500)?;
    let due_date = resolve_due_date(&input.period, &input.due_date)?;
    let db = lock_db(&state);
    // Tagihan hanya untuk rumah yang ada dan berpenghuni.
    let house_status: Option<String> = db
        .query_row("SELECT status FROM houses WHERE id = ?1", params![input.house_id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    match house_status.as_deref() {
        None => return Err(bad("Rumah yang dipilih tidak ditemukan.")),
        Some("dihuni") => {}
        Some(_) => {
            return Err(bad(
                "Rumah itu masih kosong, jadi tidak bisa diberi tagihan iuran. Tambahkan penghuni dulu.",
            ))
        }
    }
    db.execute(
        "INSERT INTO bills (house_id, period, amount, status, due_date, notes) VALUES (?1, ?2, ?3, 'belum', ?4, ?5)",
        params![input.house_id, input.period, input.amount, due_date, clean(&input.notes)],
    )
    .map_err(|_| bad("Tagihan untuk rumah dan periode itu sudah ada, atau rumah tidak ditemukan."))?;
    let id = db.last_insert_rowid();
    notify_house(&db, input.house_id, "tagihan", "Tagihan iuran baru", &format!("Tagihan iuran periode {} sebesar Rp{} sudah diterbitkan.", input.period, input.amount));
    Ok(Json(json!({ "id": id })))
}

#[derive(Deserialize)]
struct PayInput {
    #[serde(default = "default_method")]
    method: String,
}
fn default_method() -> String {
    "Tunai".to_string()
}

async fn pay_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<PayInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin", "bendahara"])?;
    if !["Tunai", "Transfer", "QRIS", "Lainnya"].contains(&clean(&input.method).as_str()) {
        return Err(bad("Cara pembayaran harus Tunai, Transfer, QRIS, atau Lainnya."));
    }
    let db = lock_db(&state);
    let bill: Option<(i64, i64, String, String)> = db
        .query_row(
            "SELECT house_id, amount, period, status FROM bills WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(db_err)?;
    let (house_id, amount, period, status) = bill.ok_or_else(not_found)?;
    if status == "lunas" {
        return Err(bad("Tagihan ini sudah lunas."));
    }
    // Transisi atomik: klik ganda tidak membuat pembayaran dobel.
    let changed = db
        .execute(
            "UPDATE bills SET status = 'lunas', paid_at = ?1, payment_method = ?2 \
             WHERE id = ?3 AND status IN ('belum', 'menunggu')",
            params![now_str(), clean(&input.method), id],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err(bad("Tagihan ini sudah lunas."));
    }
    // Bukti yang masih menunggu tidak lagi relevan setelah dicatat manual.
    let _ = db.execute(
        "UPDATE payments SET status = 'dibatalkan', reviewed_by = ?1, reviewed_at = ?2 \
         WHERE bill_id = ?3 AND status = 'menunggu'",
        params![user.id, now_str(), id],
    );
    db.execute(
        "INSERT INTO payments (bill_id, user_id, amount, method, proof_data, note, status, created_at, reviewed_by, reviewed_at) \
         VALUES (?1,?2,?3,?4,'','Dicatat manual oleh bendahara','diterima',?5,?2,?5)",
        params![id, user.id, amount, clean(&input.method), now_str()],
    )
    .map_err(db_err)?;
    notify_house(&db, house_id, "pembayaran", "Pembayaran iuran tercatat", &format!("Iuran periode {} sudah tercatat lunas.", period));
    Ok(Json(json!({ "ok": true, "status": "lunas" })))
}

async fn unpay_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin", "bendahara"])?;
    let db = lock_db(&state);
    let status: Option<String> = db
        .query_row("SELECT status FROM bills WHERE id = ?1", params![id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    match status.as_deref() {
        None => return Err(not_found()),
        Some("lunas") => {}
        Some(_) => return Err(bad("Tagihan ini belum lunas, jadi tidak bisa dibatalkan lunasnya.")),
    }
    let changed = db
        .execute(
            "UPDATE bills SET status = 'belum', paid_at = NULL, payment_method = NULL \
             WHERE id = ?1 AND status = 'lunas'",
            params![id],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err(bad("Tagihan ini belum lunas, jadi tidak bisa dibatalkan lunasnya."));
    }
    // Riwayat pembayaran yang diterima ikut dibatalkan agar keuangan sinkron.
    db.execute(
        "UPDATE payments SET status = 'dibatalkan', reviewed_by = ?1, reviewed_at = ?2 \
         WHERE bill_id = ?3 AND status = 'diterima'",
        params![user.id, now_str(), id],
    )
    .map_err(db_err)?;
    Ok(Json(json!({ "ok": true, "status": "belum" })))
}

async fn delete_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin", "bendahara"])?;
    let db = lock_db(&state);
    let exists: i64 = db
        .query_row("SELECT COUNT(*) FROM bills WHERE id = ?1", params![id], |r| r.get(0))
        .map_err(db_err)?;
    if exists == 0 {
        return Err(not_found());
    }
    db.execute("DELETE FROM payments WHERE bill_id = ?1", params![id])
        .map_err(db_err)?;
    db.execute("DELETE FROM bills WHERE id = ?1", params![id])
        .map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

// ---------- Pengumuman ----------

async fn list_announcements(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _user = auth_user(&state, &headers)?;
    let (page, per_page) = page_params(&q);
    let db = lock_db(&state);
    let total: i64 = db
        .query_row("SELECT COUNT(*) FROM announcements", [], |r| r.get(0))
        .map_err(db_err)?;
    let mut stmt = db
        .prepare(
            "SELECT a.id, a.title, a.body, a.created_at, u.name FROM announcements a \
             LEFT JOIN users u ON u.id = a.created_by ORDER BY a.id DESC LIMIT ?1 OFFSET ?2",
        )
        .map_err(db_err)?;
    let items: Vec<Value> = stmt
        .query_map(params![per_page, page_offset(page, per_page)], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "title": row.get::<_, String>(1)?,
                "body": row.get::<_, String>(2)?,
                "created_at": row.get::<_, String>(3)?,
                "author": row.get::<_, Option<String>>(4)?
            }))
        })
        .map_err(db_err)?
        .filter_map(|r| r.ok())
        .collect();
    Ok(Json(paged(items, total, page, per_page)))
}

#[derive(Deserialize)]
struct AnnouncementInput {
    title: String,
    body: String,
}

async fn create_announcement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<AnnouncementInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin", "bendahara"])?;
    if clean(&input.title).is_empty() || clean(&input.body).is_empty() {
        return Err(bad("Judul dan isi pengumuman wajib diisi."));
    }
    check_len("Judul pengumuman", &input.title, 150)?;
    check_len("Isi pengumuman", &input.body, 5000)?;
    let db = lock_db(&state);
    db.execute(
        "INSERT INTO announcements (title, body, created_by, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![clean(&input.title), clean(&input.body), user.id, now_str()],
    )
    .map_err(db_err)?;
    let id = db.last_insert_rowid();
    notify_all(&db, "pengumuman", "Pengumuman baru", &clean(&input.title), user.id);
    Ok(Json(json!({ "id": id })))
}

async fn delete_announcement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    let db = lock_db(&state);
    let changed = db
        .execute("DELETE FROM announcements WHERE id = ?1", params![id])
        .map_err(db_err)?;
    if changed == 0 {
        return Err(not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------- Laporan warga ----------

async fn list_reports(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let (page, per_page) = page_params(&q);
    let search = like_pattern(&q.get("q").cloned().unwrap_or_default());
    let status = q.get("status").cloned().unwrap_or_default();
    // Warga: laporan sendiri. Bendahara: laporan sendiri + kategori
    // iuran saja (laporan warga lain di luar iuran tidak terbaca).
    // Admin: semua.
    let own = if user.role == "warga" { user.id } else { -1 };
    let bendahara_id = if user.role == "bendahara" { user.id } else { -1 };
    let db = lock_db(&state);
    let where_sql = "WHERE (?4 = -1 OR r.user_id = ?4) \
                     AND (?7 = -1 OR r.user_id = ?7 OR lower(r.category) = 'iuran') \
                     AND (r.title LIKE ?1 ESCAPE '\\' OR r.body LIKE ?1 ESCAPE '\\') \
                     AND (?2 = '' OR r.status = ?2)";
    let total: i64 = db
        .query_row(
            &format!("SELECT COUNT(*) FROM reports r {where_sql}"),
            params![search, status, 0, own, 0, 0, bendahara_id],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    let viewer_id = user.id;
    let viewer_is_admin = user.role == "admin";
    let mut stmt = db
        .prepare(&format!(
            "SELECT r.id, r.title, r.body, r.category, r.status, r.created_at, r.updated_at, \
             u.name, CASE WHEN h.id IS NULL THEN NULL ELSE 'Blok ' || h.block || ' No. ' || h.number END, \
             r.user_id, a.name, a.mime, a.size \
             FROM reports r LEFT JOIN users u ON u.id = r.user_id \
             LEFT JOIN houses h ON h.id = r.house_id \
             LEFT JOIN report_attachments a ON a.report_id = r.id {where_sql} \
             ORDER BY r.id DESC LIMIT ?5 OFFSET ?6"
        ))
        .map_err(db_err)?;
    let items: Vec<Value> = stmt
        .query_map(params![search, status, 0, own, per_page, page_offset(page, per_page), bendahara_id], |row| {
            let owner_id = row.get::<_, Option<i64>>(9)?;
            // Metadata lampiran pun hanya untuk pemilik dan admin; isi
            // file-nya diambil lewat endpoint lampiran yang terproteksi.
            let attachment = if viewer_is_admin || owner_id == Some(viewer_id) {
                match row.get::<_, Option<String>>(10)? {
                    Some(name) => json!({
                        "name": name,
                        "mime": row.get::<_, Option<String>>(11)?,
                        "size": row.get::<_, Option<i64>>(12)?
                    }),
                    None => Value::Null,
                }
            } else {
                Value::Null
            };
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "title": row.get::<_, String>(1)?,
                "body": row.get::<_, String>(2)?,
                "category": row.get::<_, String>(3)?,
                "status": row.get::<_, String>(4)?,
                "created_at": row.get::<_, String>(5)?,
                "updated_at": row.get::<_, String>(6)?,
                "reporter": row.get::<_, Option<String>>(7)?,
                "house_label": row.get::<_, Option<String>>(8)?,
                "is_mine": owner_id == Some(viewer_id),
                "attachment": attachment
            }))
        })
        .map_err(db_err)?
        .filter_map(|r| r.ok())
        .collect();
    Ok(Json(paged(items, total, page, per_page)))
}

#[derive(Deserialize)]
struct ReportInput {
    title: String,
    body: String,
    #[serde(default = "default_category")]
    category: String,
    /// Data URI lampiran bukti opsional (JPG/PNG/WebP/PDF, maks 5 MB).
    /// Pada edit laporan: tidak dikirim = lampiran lama dipertahankan,
    /// string kosong = lampiran dihapus, data URI = lampiran diganti.
    #[serde(default)]
    attachment_data: Option<String>,
    #[serde(default)]
    attachment_name: Option<String>,
}
fn default_category() -> String {
    "Umum".to_string()
}

const REPORT_CATEGORIES: [&str; 5] = ["Umum", "Fasilitas", "Kebersihan", "Keamanan", "Iuran"];

/// Kategori laporan dibakukan ke daftar resmi (huruf besar/kecil dan
/// spasi berlebih tidak membuat kategori baru), agar batas akses
/// bendahara pada kategori iuran tidak bisa diakali ejaan.
fn report_category(category: &str) -> ApiResult<String> {
    let category = clean(category);
    if category.is_empty() {
        return Ok(default_category());
    }
    REPORT_CATEGORIES
        .iter()
        .find(|c| c.eq_ignore_ascii_case(&category))
        .map(|c| c.to_string())
        .ok_or_else(|| bad("Kategori laporan harus Umum, Fasilitas, Kebersihan, Keamanan, atau Iuran."))
}

fn validate_report_text(input: &ReportInput) -> ApiResult<String> {
    if clean(&input.title).is_empty() || clean(&input.body).is_empty() {
        return Err(bad("Judul dan isi laporan wajib diisi."));
    }
    check_len("Judul laporan", &input.title, 150)?;
    check_len("Isi laporan", &input.body, 5000)?;
    report_category(&input.category)
}

fn save_report_attachment(
    db: &Connection,
    report_id: i64,
    attachment: &ReportAttachment,
) -> ApiResult<()> {
    db.execute(
        "INSERT OR REPLACE INTO report_attachments (report_id, name, mime, size, data, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            report_id,
            attachment.name,
            attachment.mime,
            attachment.bytes.len() as i64,
            attachment.bytes,
            now_str()
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

async fn create_report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<ReportInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let category = validate_report_text(&input)?;
    let attachment =
        parse_report_attachment(input.attachment_data.as_deref(), input.attachment_name.as_deref())?;
    let mut db = lock_db(&state);
    let tx = db.transaction().map_err(db_err)?;
    tx.execute(
        "INSERT INTO reports (user_id, house_id, title, body, category, status, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'baru', ?6, ?6)",
        params![user.id, user.house_id, clean(&input.title), clean(&input.body), category, now_str()],
    )
    .map_err(db_err)?;
    let id = tx.last_insert_rowid();
    if let Some(attachment) = &attachment {
        save_report_attachment(&tx, id, attachment)?;
    }
    tx.commit().map_err(db_err)?;
    Ok(Json(json!({ "id": id })))
}

/// Edit laporan oleh pemiliknya atau admin, termasuk mengganti atau
/// menghapus lampiran buktinya.
async fn update_report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<ReportInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let category = validate_report_text(&input)?;
    // None = pertahankan, Some(None) = hapus, Some(Some(..)) = ganti.
    let attachment_change = match &input.attachment_data {
        None => None,
        Some(data) => Some(parse_report_attachment(
            Some(data),
            input.attachment_name.as_deref(),
        )?),
    };
    let mut db = lock_db(&state);
    let owner: Option<Option<i64>> = db
        .query_row("SELECT user_id FROM reports WHERE id = ?1", params![id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    let Some(owner_id) = owner else {
        return Err(not_found());
    };
    if !can_access_report_attachment(&user, owner_id) {
        return Err(forbidden());
    }
    let tx = db.transaction().map_err(db_err)?;
    tx.execute(
        "UPDATE reports SET title = ?1, body = ?2, category = ?3, updated_at = ?4 WHERE id = ?5",
        params![clean(&input.title), clean(&input.body), category, now_str(), id],
    )
    .map_err(db_err)?;
    match &attachment_change {
        None => {}
        Some(None) => {
            tx.execute("DELETE FROM report_attachments WHERE report_id = ?1", params![id])
                .map_err(db_err)?;
        }
        Some(Some(attachment)) => save_report_attachment(&tx, id, attachment)?,
    }
    tx.commit().map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

/// Unduh/lihat lampiran bukti. Hanya pemilik laporan dan admin;
/// bendahara yang bukan pemilik dan warga lain ditolak di server.
async fn get_report_attachment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Response> {
    let user = auth_user(&state, &headers)?;
    let db = lock_db(&state);
    let row: Option<(Option<i64>, Option<String>, Option<String>, Option<Vec<u8>>)> = db
        .query_row(
            "SELECT r.user_id, a.name, a.mime, a.data FROM reports r \
             LEFT JOIN report_attachments a ON a.report_id = r.id WHERE r.id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(db_err)?;
    let Some((owner_id, name, mime, data)) = row else {
        return Err(not_found());
    };
    if !can_access_report_attachment(&user, owner_id) {
        return Err(forbidden());
    }
    let (Some(name), Some(mime), Some(data)) = (name, mime, data) else {
        return Err(err(StatusCode::NOT_FOUND, "Laporan ini tidak memiliki lampiran."));
    };
    // Tipe yang disajikan hanya dari daftar putih hasil validasi unggah.
    if !matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp" | "application/pdf") {
        return Err(err(StatusCode::NOT_FOUND, "Laporan ini tidak memiliki lampiran."));
    }
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_DISPOSITION, content_disposition(&name))
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "private, no-store")
        .body(axum::body::Body::from(data))
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Terjadi kesalahan pada server."))
}

#[derive(Deserialize)]
struct ReportStatusInput {
    status: String,
}

async fn update_report_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<ReportStatusInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    if !["baru", "diproses", "selesai"].contains(&input.status.as_str()) {
        return Err(bad("Status laporan harus baru, diproses, atau selesai."));
    }
    let db = lock_db(&state);
    let reporter: Option<(Option<i64>,String)> = db.query_row("SELECT user_id, title FROM reports WHERE id=?1", params![id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db_err)?;
    let changed = db
        .execute(
            "UPDATE reports SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![input.status, now_str(), id],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err(not_found());
    }
    if let Some((Some(uid), title)) = reporter {
        if uid != user.id { notify(&db, uid, "laporan", "Status laporan berubah", &format!("Laporan \"{}\" sekarang berstatus {}.", title, input.status)); }
    }
    Ok(Json(json!({ "ok": true })))
}

async fn delete_report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let mut db = lock_db(&state);
    // Laporan contoh lama user_id-nya kosong (NULL); admin tetap bisa menghapusnya.
    let owner: Option<Option<i64>> = db
        .query_row("SELECT user_id FROM reports WHERE id = ?1", params![id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    match owner {
        None => Err(not_found()),
        Some(owner_id) => {
            if user.role != "admin" && owner_id != Some(user.id) {
                return Err(forbidden());
            }
            // Lampiran ikut terhapus bersama laporannya.
            let tx = db.transaction().map_err(db_err)?;
            tx.execute("DELETE FROM report_attachments WHERE report_id = ?1", params![id])
                .map_err(db_err)?;
            tx.execute("DELETE FROM reports WHERE id = ?1", params![id])
                .map_err(db_err)?;
            tx.commit().map_err(db_err)?;
            Ok(Json(json!({ "ok": true })))
        }
    }
}

// ---------- Jadwal ----------

async fn list_schedules(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _user = auth_user(&state, &headers)?;
    let (page, per_page) = page_params(&q);
    let kind = q.get("kind").cloned().unwrap_or_default();
    let db = lock_db(&state);
    let today_str = today().format("%Y-%m-%d").to_string();
    let total: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM schedules WHERE (?1 = '' OR kind = ?1)",
            params![kind],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    let mut stmt = db
        .prepare(
            "SELECT id, title, kind, date, time, location, pic, notes FROM schedules \
             WHERE (?1 = '' OR kind = ?1) \
             ORDER BY CASE WHEN date >= ?4 THEN 0 ELSE 1 END, \
                      CASE WHEN date >= ?4 THEN date END ASC, \
                      CASE WHEN date < ?4 THEN date END DESC, time \
             LIMIT ?2 OFFSET ?3",
        )
        .map_err(db_err)?;
    let items: Vec<Value> = stmt
        .query_map(params![kind, per_page, page_offset(page, per_page), today_str], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "title": row.get::<_, String>(1)?,
                "kind": row.get::<_, String>(2)?,
                "date": row.get::<_, String>(3)?,
                "time": row.get::<_, String>(4)?,
                "location": row.get::<_, String>(5)?,
                "pic": row.get::<_, String>(6)?,
                "notes": row.get::<_, String>(7)?
            }))
        })
        .map_err(db_err)?
        .filter_map(|r| r.ok())
        .collect();
    Ok(Json(paged(items, total, page, per_page)))
}

#[derive(Deserialize)]
struct ScheduleInput {
    title: String,
    kind: String,
    date: String,
    #[serde(default)]
    time: String,
    #[serde(default)]
    location: String,
    #[serde(default)]
    pic: String,
    #[serde(default)]
    notes: String,
}

fn validate_schedule(input: &ScheduleInput) -> ApiResult<String> {
    if clean(&input.title).is_empty() || clean(&input.date).is_empty() {
        return Err(bad("Judul dan tanggal jadwal wajib diisi."));
    }
    check_len("Judul jadwal", &input.title, 150)?;
    check_len("Lokasi", &input.location, 150)?;
    check_len("Penanggung jawab", &input.pic, 150)?;
    check_len("Catatan", &input.notes, 1000)?;
    if !["ronda", "kegiatan"].contains(&input.kind.as_str()) {
        return Err(bad("Jenis jadwal harus ronda atau kegiatan."));
    }
    if parse_date(&input.date).is_none() {
        return Err(bad("Tanggal jadwal tidak valid. Gunakan tanggal sungguhan, contoh 2026-12-25."));
    }
    if clean(&input.time).is_empty() {
        Ok(String::new())
    } else {
        parse_time(&input.time)
            .ok_or_else(|| bad("Jam jadwal tidak valid. Gunakan format jam:menit, contoh 22:00."))
    }
}

async fn create_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<ScheduleInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    let time = validate_schedule(&input)?;
    if parse_date(&input.date).map(|d| d < today()).unwrap_or(true) {
        return Err(bad("Tanggal jadwal sudah lewat. Pilih tanggal hari ini atau sesudahnya."));
    }
    let db = lock_db(&state);
    db.execute(
        "INSERT INTO schedules (title, kind, date, time, location, pic, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![clean(&input.title), input.kind, clean(&input.date), time, clean(&input.location), clean(&input.pic), clean(&input.notes)],
    )
    .map_err(db_err)?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

async fn update_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<ScheduleInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    let time = validate_schedule(&input)?;
    let db = lock_db(&state);
    // Jadwal lama boleh diedit, tetapi tanggalnya tidak boleh dipindah ke masa lampau.
    let old_date: Option<String> = db
        .query_row("SELECT date FROM schedules WHERE id = ?1", params![id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    let Some(old_date) = old_date else {
        return Err(not_found());
    };
    if clean(&input.date) != old_date && parse_date(&input.date).map(|d| d < today()).unwrap_or(true) {
        return Err(bad("Tanggal jadwal sudah lewat. Pilih tanggal hari ini atau sesudahnya."));
    }
    let changed = db
        .execute(
            "UPDATE schedules SET title = ?1, kind = ?2, date = ?3, time = ?4, location = ?5, pic = ?6, notes = ?7 WHERE id = ?8",
            params![clean(&input.title), input.kind, clean(&input.date), time, clean(&input.location), clean(&input.pic), clean(&input.notes), id],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err(not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

async fn delete_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    let db = lock_db(&state);
    let changed = db
        .execute("DELETE FROM schedules WHERE id = ?1", params![id])
        .map_err(db_err)?;
    if changed == 0 {
        return Err(not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------- Akun dan keamanan ----------
#[derive(Deserialize)]
struct ChangePasswordInput { current_password: String, new_password: String }
async fn change_password(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<ChangePasswordInput>) -> ApiResult<Json<Value>> {
    let user = auth_user_relaxed(&state, &headers)?;
    if input.new_password.len() < 8 { return Err(bad("Kata sandi baru minimal 8 karakter.")); }
    if input.new_password.chars().count() > 128 { return Err(bad("Kata sandi baru maksimal 128 karakter.")); }
    if input.new_password == input.current_password { return Err(bad("Kata sandi baru harus berbeda dari kata sandi saat ini.")); }
    let db = lock_db(&state);
    let hash: String = db.query_row("SELECT password_hash FROM users WHERE id=?1", params![user.id], |r| r.get(0)).map_err(db_err)?;
    if !verify_password(&input.current_password, &hash) { return Err(bad("Kata sandi saat ini salah.")); }
    db.execute("UPDATE users SET password_hash=?1, must_change_password=0 WHERE id=?2", params![hash_password(&input.new_password), user.id]).map_err(db_err)?;
    // Sesi lain dicabut; sesi yang sedang dipakai tetap jalan.
    let current = bearer_token(&headers).map(|t| token_hash(&t)).unwrap_or_default();
    db.execute("DELETE FROM sessions WHERE user_id=?1 AND token_hash != ?2", params![user.id, current]).map_err(db_err)?;
    let updated = db.query_row(&format!("{USER_SELECT} WHERE u.id=?1"), params![user.id], user_from_row).map_err(db_err)?;
    Ok(Json(json!({"ok":true,"user":updated,"message":"Kata sandi diganti. Sesi lain Anda sudah dicabut."})))
}
#[derive(Deserialize)]
struct RecoveryCodeInput { current_password: String }
/// Admin membuat kode pemulihan baru (kode lama langsung tidak berlaku).
async fn regenerate_recovery_code(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<RecoveryCodeInput>) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    let db = lock_db(&state);
    let hash: String = db.query_row("SELECT password_hash FROM users WHERE id=?1", params![user.id], |r| r.get(0)).map_err(db_err)?;
    if !verify_password(&input.current_password, &hash) { return Err(bad("Kata sandi saat ini salah.")); }
    let code = new_recovery_code();
    db.execute("UPDATE users SET recovery_code_hash=?1 WHERE id=?2", params![token_hash(&normalize_code(&code)), user.id]).map_err(db_err)?;
    Ok(Json(json!({"code":code,"message":"Simpan kode pemulihan ini di tempat aman. Kode lama tidak berlaku lagi, dan kode ini hanya bisa dipakai sekali."})))
}
#[derive(Deserialize)]
struct ForgotInput { username: String }
async fn forgot_password(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(input): Json<ForgotInput>,
) -> ApiResult<Json<Value>> {
    let username = clean(&input.username).to_lowercase();
    let db = lock_db(&state);
    // Rate limit lupa kata sandi: per IP+akun (maks 3 permintaan lalu
    // jeda bertahap) dan per IP untuk semua akun (maks 10). Batas
    // dihitung dari nama yang dikirim, ada atau tidaknya akun, jadi
    // tidak membocorkan akun mana yang terdaftar.
    let key = attempt_key("forgot", &addr, &username);
    let ip_key = format!("forgot-ip:{}", addr.ip());
    for k in [&key, &ip_key] {
        if let Some(minutes) = login_lock_remaining(&db, k) {
            return Err(err(
                StatusCode::TOO_MANY_REQUESTS,
                &format!("Terlalu banyak permintaan kode reset. Coba lagi dalam {minutes} menit."),
            ));
        }
    }
    record_attempt(&db, &key, 3);
    record_attempt(&db, &ip_key, 10);
    let found: Option<(i64,String,String)> = db.query_row("SELECT id,name,role FROM users WHERE username=?1 AND COALESCE(active,1)=1", params![username], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db_err)?;
    if let Some((_,name,role)) = found {
        if role != "admin" {
            let body = format!("{} ({}) meminta kode reset. Buat kode dari menu Akun.", name, username);
            let already: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM notifications WHERE kind='akun' AND title='Permintaan reset kata sandi' AND body=?1 AND is_read=0",
                    params![body],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if already == 0 {
                notify_roles(&db, &["admin"], "akun", "Permintaan reset kata sandi", &body);
            }
        }
    }
    Ok(Json(json!({"ok":true,"message":"Hunara tidak mengirim email. Pengguna biasa minta kode reset 6 angka ke admin. Admin memakai kode pemulihan yang disimpan saat pertama masuk."})))
}
#[derive(Deserialize)]
struct ResetInput { username: String, code: String, new_password: String }
async fn reset_password(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(input): Json<ResetInput>,
) -> ApiResult<Json<Value>> {
    if input.new_password.len() < 8 { return Err(bad("Kata sandi baru minimal 8 karakter.")); }
    if input.new_password.chars().count() > 128 { return Err(bad("Kata sandi baru maksimal 128 karakter.")); }
    let username = clean(&input.username).to_lowercase();
    let key = attempt_key("reset", &addr, &username);
    let db = lock_db(&state);
    if let Some(minutes) = login_lock_remaining(&db, &key) {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, &format!("Terlalu banyak percobaan kode yang salah. Coba lagi dalam {minutes} menit.")));
    }
    let row: Option<(i64,String,Option<String>,Option<String>,Option<String>)> = db.query_row(
        "SELECT id, role, reset_code_hash, reset_expires, recovery_code_hash FROM users WHERE username=?1 AND COALESCE(active,1)=1",
        params![username], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(db_err)?;
    let Some((id, role, reset_hash, expires, recovery_hash)) = row else {
        record_login_failure(&db, &key);
        return Err(bad("Kode tidak valid."));
    };
    let code_hash = token_hash(&normalize_code(&input.code));
    // Kode reset 6 angka dari admin tidak berlaku untuk akun admin;
    // admin hanya memakai kode pemulihan.
    let reset_ok = role != "admin"
        && reset_hash.as_deref() == Some(code_hash.as_str())
        && expires.as_deref().unwrap_or("") >= now_str().as_str();
    // Kode pemulihan hanya untuk admin, tanpa kedaluwarsa, sekali pakai.
    let recovery_ok = role == "admin" && recovery_hash.as_deref() == Some(code_hash.as_str());
    if !reset_ok && !recovery_ok {
        record_login_failure(&db, &key);
        return Err(bad("Kode salah atau sudah kedaluwarsa. Pengguna biasa minta kode baru ke admin; admin periksa lagi kode pemulihannya."));
    }
    clear_login_failures(&db, &key);
    clear_login_failures(&db, &attempt_key("login", &addr, &username));
    if recovery_ok {
        db.execute("UPDATE users SET password_hash=?1, must_change_password=0, reset_code_hash=NULL, reset_expires=NULL, recovery_code_hash=NULL WHERE id=?2", params![hash_password(&input.new_password), id]).map_err(db_err)?;
    } else {
        db.execute("UPDATE users SET password_hash=?1, must_change_password=0, reset_code_hash=NULL, reset_expires=NULL WHERE id=?2", params![hash_password(&input.new_password), id]).map_err(db_err)?;
    }
    db.execute("DELETE FROM sessions WHERE user_id=?1", params![id]).map_err(db_err)?;
    Ok(Json(json!({"ok":true,"message":"Kata sandi berhasil diganti. Silakan masuk dengan kata sandi baru."})))
}
async fn list_users(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?; require_role(&user, &["admin"])?;
    let db = lock_db(&state);
    let mut stmt = db.prepare(&format!("{USER_SELECT} ORDER BY u.role, u.name")).map_err(db_err)?;
    let items: Vec<Value> = stmt.query_map([], |row| { let u=user_from_row(row)?; Ok(json!({"id":u.id,"username":u.username,"name":u.name,"role":u.role,"house_id":u.house_id,"house_label":u.house_label,"active":u.active,"must_change_password":u.must_change_password,"avatar_data":u.avatar_data})) }).map_err(db_err)?.filter_map(|r| r.ok()).collect();
    Ok(Json(json!({"items":items})))
}
#[derive(Deserialize)]
struct CreateUserInput { username: String, name: String, password: String, role: String, #[serde(default)] house_id: Option<i64> }
async fn create_user(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<CreateUserInput>) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?; require_role(&user, &["admin"])?;
    let username = clean(&input.username).to_lowercase();
    let name = clean(&input.name);
    if username.len() < 3 || username.len() > 32 || !username.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')) {
        return Err(bad("Nama pengguna 3 sampai 32 karakter, hanya huruf kecil, angka, titik, garis bawah, atau tanda hubung."));
    }
    if name.is_empty() { return Err(bad("Nama wajib diisi.")); }
    check_len("Nama", &name, 100)?;
    if input.password.len() < 8 { return Err(bad("Kata sandi awal minimal 8 karakter.")); }
    if input.password.chars().count() > 128 { return Err(bad("Kata sandi awal maksimal 128 karakter.")); }
    if !matches!(input.role.as_str(), "bendahara" | "warga") {
        return Err(bad("Peran pengguna baru hanya Bendahara atau Warga."));
    }
    let house_id = if input.role == "warga" {
        Some(input.house_id.ok_or_else(|| bad("Pengguna warga wajib dikaitkan ke rumah."))?)
    } else { None };
    let db = lock_db(&state);
    if let Some(hid) = house_id {
        let exists: i64 = db.query_row("SELECT COUNT(*) FROM houses WHERE id=?1", params![hid], |r| r.get(0)).map_err(db_err)?;
        if exists == 0 { return Err(bad("Rumah yang dipilih tidak ditemukan.")); }
    }
    let taken: i64 = db.query_row("SELECT COUNT(*) FROM users WHERE username=?1", params![username], |r| r.get(0)).map_err(db_err)?;
    if taken > 0 { return Err(bad("Nama pengguna sudah dipakai. Pilih nama pengguna lain.")); }
    db.execute(
        "INSERT INTO users (username, password_hash, name, role, house_id, active, is_demo, must_change_password) VALUES (?1, ?2, ?3, ?4, ?5, 1, 0, 1)",
        params![username, hash_password(&input.password), name, input.role, house_id],
    ).map_err(db_err)?;
    let id = db.last_insert_rowid();
    Ok(Json(json!({"ok":true,"id":id,"username":username,"role":input.role,"house_id":house_id})))
}
#[derive(Deserialize)]
struct UserAdminInput { #[serde(default)] active: Option<bool>, #[serde(default)] new_password: Option<String> }
async fn update_user_admin(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Json(input): Json<UserAdminInput>) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?; require_role(&user, &["admin"])?;
    // Semua validasi dilakukan sebelum ada perubahan apa pun, lalu
    // perubahan disimpan dalam satu transaksi: update pengguna atomik,
    // tidak ada keadaan setengah berubah (mis. akun terlanjur nonaktif
    // padahal kata sandi barunya ditolak).
    if id == user.id && input.active == Some(false) { return Err(bad("Anda tidak bisa menonaktifkan akun sendiri.")); }
    if id == user.id && input.new_password.is_some() {
        return Err(bad("Ganti kata sandi Anda sendiri lewat formulir Ganti kata sandi, bukan dari daftar pengguna."));
    }
    if let Some(pw) = &input.new_password {
        if pw.len() < 8 { return Err(bad("Kata sandi baru minimal 8 karakter.")); }
        if pw.chars().count() > 128 { return Err(bad("Kata sandi baru maksimal 128 karakter.")); }
    }
    let mut db = lock_db(&state);
    let target: Option<(String, String)> = db
        .query_row("SELECT username, role FROM users WHERE id=?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(db_err)?;
    let Some((_username, role)) = target else { return Err(not_found()) };
    if input.active == Some(false) && role == "admin" {
        let admins: i64 = db.query_row("SELECT COUNT(*) FROM users WHERE role='admin' AND COALESCE(active,1)=1", [], |r| r.get(0)).map_err(db_err)?;
        if admins <= 1 { return Err(bad("Admin terakhir yang aktif tidak bisa dinonaktifkan.")); }
    }
    let tx = db.transaction().map_err(db_err)?;
    if let Some(active) = input.active {
        tx.execute("UPDATE users SET active=?1 WHERE id=?2", params![active as i64, id]).map_err(db_err)?;
    }
    if let Some(pw) = &input.new_password {
        // Kata sandi yang ditentukan admin wajib diganti pemilik akun.
        tx.execute("UPDATE users SET password_hash=?1, must_change_password=1 WHERE id=?2", params![hash_password(pw), id]).map_err(db_err)?;
    }
    if input.active == Some(false) || input.new_password.is_some() {
        tx.execute("DELETE FROM sessions WHERE user_id=?1", params![id]).map_err(db_err)?;
    }
    tx.commit().map_err(db_err)?;
    Ok(Json(json!({"ok":true})))
}

/// Hapus pengguna oleh admin. Pengaman riwayat: pengguna yang punya
/// riwayat penting (pembayaran, laporan, pemesanan, pengumuman, atau
/// pengeluaran) tidak bisa dihapus agar catatan tidak hilang; sarannya
/// nonaktifkan akunnya. Admin tidak bisa menghapus dirinya sendiri,
/// dan admin terakhir tidak bisa dihapus.
async fn delete_user_admin(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?; require_role(&user, &["admin"])?;
    if id == user.id { return Err(bad("Anda tidak bisa menghapus akun sendiri.")); }
    let mut db = lock_db(&state);
    let target: Option<(String, String)> = db
        .query_row("SELECT username, role FROM users WHERE id=?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(db_err)?;
    let Some((username, role)) = target else { return Err(not_found()) };
    if role == "admin" {
        let admins: i64 = db.query_row("SELECT COUNT(*) FROM users WHERE role='admin'", [], |r| r.get(0)).map_err(db_err)?;
        if admins <= 1 { return Err(bad("Admin terakhir tidak bisa dihapus.")); }
    }
    let checks: [(&str, &str); 5] = [
        ("SELECT COUNT(*) FROM payments WHERE user_id=?1 OR reviewed_by=?1", "riwayat pembayaran"),
        ("SELECT COUNT(*) FROM reports WHERE user_id=?1", "laporan warga"),
        ("SELECT COUNT(*) FROM bookings WHERE user_id=?1", "pemesanan fasilitas"),
        ("SELECT COUNT(*) FROM announcements WHERE created_by=?1", "pengumuman"),
        ("SELECT COUNT(*) FROM expenses WHERE created_by=?1", "catatan pengeluaran"),
    ];
    let mut blockers: Vec<String> = Vec::new();
    for (sql, label) in checks {
        let n: i64 = db.query_row(sql, params![id], |r| r.get(0)).unwrap_or(0);
        if n > 0 { blockers.push(format!("{n} {label}")); }
    }
    if !blockers.is_empty() {
        return Err(bad(&format!(
            "Pengguna {username} tidak bisa dihapus karena punya {}. Nonaktifkan akunnya saja agar riwayat tetap utuh dan ia tidak bisa masuk lagi.",
            blockers.join(", ")
        )));
    }
    let tx = db.transaction().map_err(db_err)?;
    tx.execute("DELETE FROM notifications WHERE user_id=?1", params![id]).map_err(db_err)?;
    tx.execute("DELETE FROM sessions WHERE user_id=?1", params![id]).map_err(db_err)?;
    let changed = tx.execute("DELETE FROM users WHERE id=?1", params![id]).map_err(db_err)?;
    if changed == 0 { return Err(not_found()); }
    tx.commit().map_err(db_err)?;
    Ok(Json(json!({"ok":true,"message":format!("Pengguna {username} dihapus.")})))
}
#[derive(Deserialize)]
struct AvatarInput { avatar_data: String }

/// Simpan foto profil pengguna `target_id`. Pemanggil wajib pemiliknya
/// sendiri atau admin; aturan ini diperiksa di server.
fn store_avatar(
    state: &AppState,
    caller: &User,
    target_id: i64,
    avatar: Option<String>,
) -> ApiResult<()> {
    if caller.id != target_id && caller.role != "admin" {
        return Err(forbidden());
    }
    let db = lock_db(&state);
    let changed = db
        .execute(
            "UPDATE users SET avatar_data = ?1 WHERE id = ?2",
            params![avatar, target_id],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err(not_found());
    }
    Ok(())
}

async fn upload_my_avatar(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<AvatarInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    let avatar = parse_avatar_data(&input.avatar_data)?;
    store_avatar(&state, &user, user.id, Some(avatar))?;
    let db = lock_db(&state);
    let updated = db
        .query_row(
            &format!("{USER_SELECT} WHERE u.id = ?1"),
            params![user.id],
            user_from_row,
        )
        .map_err(db_err)?;
    Ok(Json(json!({
        "ok": true,
        "user": updated,
        "message": "Foto profil terpasang."
    })))
}

async fn delete_my_avatar(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    store_avatar(&state, &user, user.id, None)?;
    let db = lock_db(&state);
    let updated = db
        .query_row(
            &format!("{USER_SELECT} WHERE u.id = ?1"),
            params![user.id],
            user_from_row,
        )
        .map_err(db_err)?;
    Ok(Json(json!({
        "ok": true,
        "user": updated,
        "message": "Foto profil dihapus."
    })))
}

/// Admin memasang/mengganti foto profil pengguna lain.
async fn upload_user_avatar_admin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<AvatarInput>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    let avatar = parse_avatar_data(&input.avatar_data)?;
    store_avatar(&state, &user, id, Some(avatar))?;
    Ok(Json(json!({ "ok": true, "message": "Foto profil pengguna terpasang." })))
}

/// Admin menghapus foto profil pengguna lain.
async fn delete_user_avatar_admin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?;
    require_role(&user, &["admin"])?;
    store_avatar(&state, &user, id, None)?;
    Ok(Json(json!({ "ok": true, "message": "Foto profil pengguna dihapus." })))
}

async fn make_reset_code(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let user = auth_user(&state, &headers)?; require_role(&user, &["admin"])?;
    let mut bytes=[0u8;4]; rand::rng().fill_bytes(&mut bytes);
    let code = format!("{:06}", u32::from_be_bytes(bytes)%1_000_000);
    let expires=(Local::now()+Duration::hours(24)).format("%Y-%m-%d %H:%M:%S").to_string();
    let db=lock_db(&state);
    let role: Option<String> = db.query_row("SELECT role FROM users WHERE id=?1", params![id], |r| r.get(0)).optional().map_err(db_err)?;
    match role.as_deref() {
        None => return Err(not_found()),
        Some("admin") => return Err(bad("Kode reset tidak dibuat untuk admin. Admin memakai kode pemulihan.")),
        Some(_) => {}
    }
    db.execute("UPDATE users SET reset_code_hash=?1, reset_expires=?2 WHERE id=?3", params![token_hash(&normalize_code(&code)),expires,id]).map_err(db_err)?;
    Ok(Json(json!({"code":code,"expires_at":expires,"message":"Sampaikan kode ini langsung ke warga. Berlaku 24 jam dan hanya sekali pakai."})))
}
// ---------- Notifikasi ----------
async fn list_notifications(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let db=lock_db(&state);
    let unread:i64=db.query_row("SELECT COUNT(*) FROM notifications WHERE user_id=?1 AND is_read=0",params![user.id],|r|r.get(0)).unwrap_or(0);
    let mut stmt=db.prepare("SELECT id,kind,title,body,is_read,created_at FROM notifications WHERE user_id=?1 ORDER BY id DESC LIMIT 50").map_err(db_err)?;
    let items:Vec<Value>=stmt.query_map(params![user.id],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,"body":r.get::<_,String>(3)?,"is_read":r.get::<_,i64>(4)?!=0,"created_at":r.get::<_,String>(5)?}))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
    Ok(Json(json!({"items":items,"unread":unread})))
}
async fn read_notification(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let db=lock_db(&state);
    let changed=db.execute("UPDATE notifications SET is_read=1 WHERE id=?1 AND user_id=?2",params![id,user.id]).map_err(db_err)?;
    if changed==0 { return Err(not_found()); }
    let unread:i64=db.query_row("SELECT COUNT(*) FROM notifications WHERE user_id=?1 AND is_read=0",params![user.id],|r|r.get(0)).unwrap_or(0);
    Ok(Json(json!({"ok":true,"unread":unread})))
}
async fn read_notifications(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let db=lock_db(&state);
    db.execute("UPDATE notifications SET is_read=1 WHERE user_id=?1",params![user.id]).map_err(db_err)?;
    Ok(Json(json!({"ok":true})))
}

// ---------- Pembayaran bukti ----------
#[derive(Deserialize)]
struct ProofInput { method:String, #[serde(default)] proof_data:String, #[serde(default)] note:String }
async fn upload_proof(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Json(input): Json<ProofInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?;
    // Bukti hanya diunggah warga pemilik rumah. Bendahara/admin tidak
    // mengunggah bukti atas nama warga (mereka mencatat pembayaran
    // manual), jadi tidak ada yang memverifikasi unggahannya sendiri.
    if user.role != "warga" {
        return Err(err(StatusCode::FORBIDDEN, "Bukti pembayaran hanya diunggah warga pemilik rumah. Bendahara dan admin mencatat pembayaran manual lewat Catat Bayar."));
    }
    if !["Tunai", "Transfer", "QRIS", "Lainnya"].contains(&clean(&input.method).as_str()) {
        return Err(bad("Cara pembayaran harus Tunai, Transfer, QRIS, atau Lainnya."));
    }
    check_len("Catatan bukti", &input.note, 500)?;
    if !valid_image_data(&input.proof_data) { return Err(bad("Bukti harus gambar PNG, JPG, atau WebP yang utuh di bawah sekitar 2 MB.")); }
    let db=lock_db(&state);
    let bill:Option<(i64,i64,String,String)>=db.query_row("SELECT house_id,amount,period,status FROM bills WHERE id=?1",params![id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db_err)?;
    let (house_id,amount,period,status)=bill.ok_or_else(not_found)?;
    if user.role=="warga" && user.house_id!=Some(house_id) { return Err(forbidden()); }
    if status=="lunas" { return Err(bad("Tagihan ini sudah lunas.")); }
    if status=="menunggu" { return Err(bad("Bukti pembayaran tagihan ini sedang menunggu verifikasi.")); }
    let changed=db.execute("UPDATE bills SET status='menunggu' WHERE id=?1 AND status='belum'",params![id]).map_err(db_err)?;
    if changed==0 { return Err(bad("Bukti pembayaran tagihan ini sedang menunggu verifikasi atau sudah lunas.")); }
    db.execute("INSERT INTO payments (bill_id,user_id,amount,method,proof_data,note,status,created_at) VALUES (?1,?2,?3,?4,?5,?6,'menunggu',?7)",
        params![id,user.id,amount,clean(&input.method),input.proof_data,clean(&input.note),now_str()]).map_err(db_err)?;
    let pid=db.last_insert_rowid();
    notify_roles(&db,&["admin","bendahara"],"pembayaran","Bukti pembayaran masuk",&format!("Bukti iuran periode {} menunggu verifikasi.",period));
    Ok(Json(json!({"id":pid,"status":"menunggu","message":"Bukti terkirim. Bendahara akan memverifikasi."})))
}
async fn list_payments(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let (page,per_page)=page_params(&q);
    let status=q.get("status").cloned().unwrap_or_default();
    let own=if user.role=="warga"{user.house_id.unwrap_or(-1)}else{-1};
    let db=lock_db(&state);
    let where_sql="WHERE (?3=-1 OR b.house_id=?3) AND (?1='' OR p.status=?1)";
    let total:i64=db.query_row(&format!("SELECT COUNT(*) FROM payments p JOIN bills b ON b.id=p.bill_id {where_sql}"),params![status,0,own],|r|r.get(0)).map_err(db_err)?;
    let mut stmt=db.prepare(&format!("SELECT p.id,p.bill_id,b.house_id,'Blok '||h.block||' No. '||h.number,b.period,p.amount,p.method,p.proof_data,p.note,p.status,p.created_at,p.reviewed_at,u.name,p.user_id \
        FROM payments p JOIN bills b ON b.id=p.bill_id JOIN houses h ON h.id=b.house_id LEFT JOIN users u ON u.id=p.user_id {where_sql} ORDER BY p.id DESC LIMIT ?4 OFFSET ?5")).map_err(db_err)?;
    let items:Vec<Value>=stmt.query_map(params![status,0,own,per_page,page_offset(page,per_page)],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"bill_id":r.get::<_,i64>(1)?,"house_id":r.get::<_,i64>(2)?,"house_label":r.get::<_,String>(3)?,"period":r.get::<_,String>(4)?,"amount":r.get::<_,i64>(5)?,"method":r.get::<_,String>(6)?,"proof_data":r.get::<_,String>(7)?,"note":r.get::<_,String>(8)?,"status":r.get::<_,String>(9)?,"created_at":r.get::<_,String>(10)?,"reviewed_at":r.get::<_,Option<String>>(11)?,"submitted_by":r.get::<_,Option<String>>(12)?,"submitted_by_id":r.get::<_,Option<i64>>(13)?}))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
    Ok(Json(paged(items,total,page,per_page)))
}
#[derive(Deserialize)]
struct VerifyInput { accept: bool }
async fn verify_payment(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Json(input): Json<VerifyInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin","bendahara"])?;
    let db=lock_db(&state);
    let row:Option<(i64,String,i64,String,String,String,Option<i64>)>=db.query_row("SELECT p.bill_id,p.status,b.house_id,b.period,p.method,b.status,p.user_id FROM payments p JOIN bills b ON b.id=p.bill_id WHERE p.id=?1",params![id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).optional().map_err(db_err)?;
    let (bill_id,status,house_id,period,method,bill_status,submitted_by)=row.ok_or_else(not_found)?;
    if submitted_by == Some(user.id) {
        return Err(err(StatusCode::FORBIDDEN, "Anda tidak bisa memverifikasi bukti pembayaran yang Anda unggah sendiri."));
    }
    if status!="menunggu" { return Err(bad("Pembayaran ini sudah diverifikasi.")); }
    if bill_status=="lunas" {
        // Tagihan sudah lunas lewat jalur lain; bukti ini tidak boleh diterima dobel.
        db.execute("UPDATE payments SET status='dibatalkan',reviewed_by=?1,reviewed_at=?2 WHERE id=?3 AND status='menunggu'",params![user.id,now_str(),id]).map_err(db_err)?;
        return Err(bad("Tagihan ini sudah lunas, jadi bukti ini dibatalkan agar tidak dobel."));
    }
    if input.accept {
        let changed=db.execute("UPDATE bills SET status='lunas',paid_at=?1,payment_method=?2 WHERE id=?3 AND status IN ('belum','menunggu')",params![now_str(),method,bill_id]).map_err(db_err)?;
        if changed==0 { return Err(bad("Tagihan ini sudah lunas.")); }
        db.execute("UPDATE payments SET status='diterima',reviewed_by=?1,reviewed_at=?2 WHERE id=?3 AND status='menunggu'",params![user.id,now_str(),id]).map_err(db_err)?;
        notify_house(&db,house_id,"pembayaran","Pembayaran terverifikasi",&format!("Iuran periode {} sudah lunas.",period));
        Ok(Json(json!({"ok":true,"status":"lunas"})))
    } else {
        db.execute("UPDATE payments SET status='ditolak',reviewed_by=?1,reviewed_at=?2 WHERE id=?3",params![user.id,now_str(),id]).map_err(db_err)?;
        db.execute("UPDATE bills SET status='belum' WHERE id=?1 AND status='menunggu'",params![bill_id]).map_err(db_err)?;
        notify_house(&db,house_id,"pembayaran","Bukti pembayaran ditolak",&format!("Bukti iuran periode {} ditolak. Periksa lagi lalu unggah ulang.",period));
        Ok(Json(json!({"ok":true,"status":"belum"})))
    }
}

// ---------- Kendaraan dan tamu ----------
async fn list_vehicles(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let (page,per_page)=page_params(&q);
    let search=like_pattern(&q.get("q").cloned().unwrap_or_default());
    let own=if user.role=="warga"{user.house_id.unwrap_or(-1)}else{-1};
    let db=lock_db(&state);
    let where_sql="WHERE (?3=-1 OR v.house_id=?3) AND (v.plate LIKE ?1 ESCAPE '\\' OR v.owner_name LIKE ?1 ESCAPE '\\' OR h.block LIKE ?1 ESCAPE '\\' OR h.number LIKE ?1 ESCAPE '\\' OR ('Blok '||h.block||' No. '||h.number) LIKE ?1 ESCAPE '\\')";
    let total:i64=db.query_row(&format!("SELECT COUNT(*) FROM vehicles v JOIN houses h ON h.id=v.house_id {where_sql}"),params![search,0,own],|r|r.get(0)).map_err(db_err)?;
    let mut stmt=db.prepare(&format!("SELECT v.id,v.house_id,'Blok '||h.block||' No. '||h.number,v.plate,v.kind,v.brand,v.owner_name,v.notes FROM vehicles v JOIN houses h ON h.id=v.house_id {where_sql} ORDER BY h.block,v.plate LIMIT ?4 OFFSET ?5")).map_err(db_err)?;
    let items:Vec<Value>=stmt.query_map(params![search,0,own,per_page,page_offset(page,per_page)],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"house_id":r.get::<_,i64>(1)?,"house_label":r.get::<_,String>(2)?,"plate":r.get::<_,String>(3)?,"kind":r.get::<_,String>(4)?,"brand":r.get::<_,String>(5)?,"owner_name":r.get::<_,String>(6)?,"notes":r.get::<_,String>(7)?}))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
    Ok(Json(paged(items,total,page,per_page)))
}
#[derive(Deserialize)]
struct VehicleInput { house_id:i64, plate:String, #[serde(default="default_vehicle")] kind:String, #[serde(default)] brand:String, #[serde(default)] owner_name:String, #[serde(default)] notes:String }
fn default_vehicle()->String{"Mobil".to_string()}
async fn create_vehicle(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<VehicleInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?;
    // Hanya admin (semua rumah) dan warga (rumahnya sendiri) yang
    // mengelola kendaraan. Bendahara tidak mengelola kendaraan rumah
    // lain; ia hanya bisa melihat daftarnya.
    if user.role=="bendahara" && user.house_id!=Some(input.house_id) { return Err(forbidden()); }
    if user.role=="warga" && user.house_id!=Some(input.house_id) { return Err(forbidden()); }
    if clean(&input.plate).is_empty() { return Err(bad("Nomor polisi wajib diisi.")); }
    check_len("Nomor polisi", &input.plate, 20)?;
    check_len("Merek", &input.brand, 100)?;
    check_len("Nama pemilik", &input.owner_name, 100)?;
    check_len("Catatan", &input.notes, 500)?;
    if !["Mobil", "Motor", "Lainnya"].contains(&clean(&input.kind).as_str()) {
        return Err(bad("Jenis kendaraan harus Mobil, Motor, atau Lainnya."));
    }
    let db=lock_db(&state);
    db.execute("INSERT INTO vehicles (house_id,plate,kind,brand,owner_name,notes) VALUES (?1,?2,?3,?4,?5,?6)",
        params![input.house_id,clean(&input.plate).to_uppercase(),clean(&input.kind),clean(&input.brand),clean(&input.owner_name),clean(&input.notes)])
        .map_err(|_|bad("Nomor polisi itu sudah terdaftar, atau rumah tidak ditemukan."))?;
    Ok(Json(json!({"id":db.last_insert_rowid()})))
}
async fn delete_vehicle(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let db=lock_db(&state);
    let house:Option<i64>=db.query_row("SELECT house_id FROM vehicles WHERE id=?1",params![id],|r|r.get(0)).optional().map_err(db_err)?;
    let house=house.ok_or_else(not_found)?;
    if user.role!="admin" && user.house_id!=Some(house) { return Err(forbidden()); }
    db.execute("DELETE FROM vehicles WHERE id=?1",params![id]).map_err(db_err)?;
    Ok(Json(json!({"ok":true})))
}
async fn list_guests(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let (page,per_page)=page_params(&q);
    let search=like_pattern(&q.get("q").cloned().unwrap_or_default());
    let own=if user.role=="warga"{user.house_id.unwrap_or(-1)}else{-1};
    let db=lock_db(&state);
    let where_sql="WHERE (?3=-1 OR g.house_id=?3) AND (g.name LIKE ?1 ESCAPE '\\' OR g.plate LIKE ?1 ESCAPE '\\' OR g.purpose LIKE ?1 ESCAPE '\\')";
    let total:i64=db.query_row(&format!("SELECT COUNT(*) FROM guests g {where_sql}"),params![search,0,own],|r|r.get(0)).map_err(db_err)?;
    let mut stmt=db.prepare(&format!("SELECT g.id,g.name,g.house_id,'Blok '||h.block||' No. '||h.number,g.purpose,g.plate,g.check_in,g.check_out FROM guests g JOIN houses h ON h.id=g.house_id {where_sql} ORDER BY g.id DESC LIMIT ?4 OFFSET ?5")).map_err(db_err)?;
    let items:Vec<Value>=stmt.query_map(params![search,0,own,per_page,page_offset(page,per_page)],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"house_id":r.get::<_,i64>(2)?,"house_label":r.get::<_,String>(3)?,"purpose":r.get::<_,String>(4)?,"plate":r.get::<_,String>(5)?,"check_in":r.get::<_,String>(6)?,"check_out":r.get::<_,Option<String>>(7)?}))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
    Ok(Json(paged(items,total,page,per_page)))
}
#[derive(Deserialize)]
struct GuestInput { name:String, house_id:i64, #[serde(default)] purpose:String, #[serde(default)] plate:String }
async fn create_guest(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<GuestInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin","bendahara"])?;
    if clean(&input.name).is_empty() { return Err(bad("Nama tamu wajib diisi.")); }
    check_len("Nama tamu", &input.name, 100)?;
    check_len("Keperluan", &input.purpose, 200)?;
    check_len("Nomor polisi", &input.plate, 20)?;
    let db=lock_db(&state);
    db.execute("INSERT INTO guests (name,house_id,purpose,plate,check_in) VALUES (?1,?2,?3,?4,?5)",
        params![clean(&input.name),input.house_id,clean(&input.purpose),clean(&input.plate).to_uppercase(),now_str()])
        .map_err(|_|bad("Rumah tujuan tidak ditemukan."))?;
    Ok(Json(json!({"id":db.last_insert_rowid()})))
}
async fn checkout_guest(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin","bendahara"])?;
    let db=lock_db(&state);
    let changed=db.execute("UPDATE guests SET check_out=?1 WHERE id=?2 AND check_out IS NULL",params![now_str(),id]).map_err(db_err)?;
    if changed==0 { return Err(bad("Tamu tidak ditemukan atau sudah keluar.")); }
    Ok(Json(json!({"ok":true})))
}

// ---------- Fasilitas ----------
async fn list_facilities(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let _user=auth_user(&state,&headers)?; let db=lock_db(&state);
    let mut stmt=db.prepare("SELECT id,name,description,capacity FROM facilities WHERE active=1 ORDER BY name").map_err(db_err)?;
    let items:Vec<Value>=stmt.query_map([],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"description":r.get::<_,String>(2)?,"capacity":r.get::<_,i64>(3)?}))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
    Ok(Json(json!({"items":items})))
}
#[derive(Deserialize)]
struct FacilityInput { name:String, #[serde(default)] description:String, #[serde(default)] capacity:i64 }
async fn create_facility(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<FacilityInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin"])?;
    if clean(&input.name).is_empty() { return Err(bad("Nama fasilitas wajib diisi.")); }
    check_len("Nama fasilitas", &input.name, 100)?;
    check_len("Keterangan fasilitas", &input.description, 1000)?;
    if !(1..=100_000).contains(&input.capacity) {
        return Err(bad("Kapasitas fasilitas harus antara 1 dan 100.000 orang."));
    }
    let db=lock_db(&state);
    db.execute("INSERT INTO facilities(name,description,capacity,active) VALUES(?1,?2,?3,1)",params![clean(&input.name),clean(&input.description),input.capacity])
        .map_err(|_|bad("Fasilitas dengan nama itu sudah ada."))?;
    Ok(Json(json!({"id":db.last_insert_rowid()})))
}
async fn list_bookings(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let (page,per_page)=page_params(&q);
    let own=if q.get("mine").map(|v|v=="1").unwrap_or(false) || user.role=="warga" {user.id} else {-1};
    let db=lock_db(&state);
    let today_str=today().format("%Y-%m-%d").to_string();
    let total:i64=db.query_row("SELECT COUNT(*) FROM bookings WHERE (?1=-1 OR user_id=?1) AND status='aktif'",params![own],|r|r.get(0)).map_err(db_err)?;
    let mut stmt=db.prepare("SELECT b.id,b.facility_id,f.name,b.user_id,u.name,b.title,b.date,b.start_time,b.end_time,b.status,COALESCE(b.participants,1) FROM bookings b JOIN facilities f ON f.id=b.facility_id LEFT JOIN users u ON u.id=b.user_id WHERE (?1=-1 OR b.user_id=?1) AND b.status='aktif' ORDER BY CASE WHEN b.date>=?4 THEN 0 ELSE 1 END, CASE WHEN b.date>=?4 THEN b.date END ASC, CASE WHEN b.date<?4 THEN b.date END DESC, b.start_time LIMIT ?2 OFFSET ?3").map_err(db_err)?;
    let items:Vec<Value>=stmt.query_map(params![own,per_page,page_offset(page,per_page),today_str],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"facility_id":r.get::<_,i64>(1)?,"facility_name":r.get::<_,String>(2)?,"user_id":r.get::<_,i64>(3)?,"booked_by":r.get::<_,Option<String>>(4)?,"title":r.get::<_,String>(5)?,"date":r.get::<_,String>(6)?,"start_time":r.get::<_,String>(7)?,"end_time":r.get::<_,String>(8)?,"status":r.get::<_,String>(9)?,"participants":r.get::<_,i64>(10).unwrap_or(1)}))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
    Ok(Json(paged(items,total,page,per_page)))
}
#[derive(Deserialize)]
struct BookingInput { facility_id:i64, title:String, date:String, start_time:String, end_time:String, #[serde(default="default_participants")] participants:i64 }
fn default_participants()->i64{1}
async fn create_booking(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<BookingInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?;
    if clean(&input.title).is_empty() {
        return Err(bad("Nama acara wajib diisi."));
    }
    check_len("Nama acara", &input.title, 150)?;
    if !(1..=100_000).contains(&input.participants) {
        return Err(bad("Jumlah peserta harus antara 1 dan 100.000 orang."));
    }
    let Some(date)=parse_date(&input.date) else {
        return Err(bad("Tanggal pemesanan tidak valid. Gunakan tanggal sungguhan, contoh 2026-12-25."));
    };
    let (Some(start_time),Some(end_time))=(parse_time(&input.start_time),parse_time(&input.end_time)) else {
        return Err(bad("Jam pemesanan tidak valid. Gunakan format jam:menit, contoh 19:00."));
    };
    if start_time>=end_time {
        return Err(bad("Jam selesai harus setelah jam mulai."));
    }
    if date<today() {
        return Err(bad("Tanggal pemesanan sudah lewat. Pilih tanggal hari ini atau sesudahnya."));
    }
    if date==today() && start_time<=Local::now().format("%H:%M").to_string() {
        return Err(bad("Jam mulai pemesanan hari ini sudah lewat. Pilih jam sesudah sekarang."));
    }
    let db=lock_db(&state);
    let capacity: Option<i64> = db.query_row("SELECT capacity FROM facilities WHERE id=?1 AND active=1", params![input.facility_id], |r| r.get(0)).optional().map_err(db_err)?;
    let Some(capacity) = capacity else { return Err(bad("Fasilitas tidak ditemukan.")); };
    if capacity > 0 && input.participants > capacity {
        return Err(bad(&format!("Jumlah peserta melebihi kapasitas fasilitas ({capacity} orang).")));
    }
    let conflict:i64=db.query_row("SELECT COUNT(*) FROM bookings WHERE facility_id=?1 AND date=?2 AND status='aktif' AND start_time < ?4 AND end_time > ?3",
        params![input.facility_id,clean(&input.date),start_time,end_time],|r|r.get(0)).map_err(db_err)?;
    if conflict>0 { return Err(bad("Jadwal bentrok dengan pemesanan lain pada fasilitas dan jam itu.")); }
    db.execute("INSERT INTO bookings(facility_id,user_id,house_id,title,date,start_time,end_time,status,created_at,participants) VALUES(?1,?2,?3,?4,?5,?6,?7,'aktif',?8,?9)",
        params![input.facility_id,user.id,user.house_id,clean(&input.title),clean(&input.date),start_time,end_time,now_str(),input.participants])
        .map_err(|_|bad("Fasilitas tidak ditemukan."))?;
    let id=db.last_insert_rowid();
    notify_roles(&db,&["admin"],"fasilitas","Pemesanan fasilitas baru",&format!("{} memesan fasilitas pada {} jam {} sampai {}.",user.name,input.date,start_time,end_time));
    Ok(Json(json!({"id":id})))
}
async fn cancel_booking(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; let db=lock_db(&state);
    let owner:Option<i64>=db.query_row("SELECT user_id FROM bookings WHERE id=?1 AND status='aktif'",params![id],|r|r.get(0)).optional().map_err(db_err)?;
    let owner=owner.ok_or_else(not_found)?;
    if user.role!="admin" && owner!=user.id { return Err(forbidden()); }
    db.execute("UPDATE bookings SET status='batal' WHERE id=?1",params![id]).map_err(db_err)?;
    Ok(Json(json!({"ok":true})))
}

// ---------- Keuangan ----------
async fn list_expenses(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin","bendahara"])?;
    let (page,per_page)=page_params(&q); let month=q.get("month").cloned().unwrap_or_default();
    check_month_param(&month)?;
    let db=lock_db(&state);
    let total:i64=db.query_row("SELECT COUNT(*) FROM expenses WHERE (?1='' OR substr(date,1,7)=?1)",params![month],|r|r.get(0)).map_err(db_err)?;
    let mut stmt=db.prepare("SELECT id,date,category,description,amount FROM expenses WHERE (?1='' OR substr(date,1,7)=?1) ORDER BY date DESC,id DESC LIMIT ?2 OFFSET ?3").map_err(db_err)?;
    let items:Vec<Value>=stmt.query_map(params![month,per_page,page_offset(page,per_page)],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"date":r.get::<_,String>(1)?,"category":r.get::<_,String>(2)?,"description":r.get::<_,String>(3)?,"amount":r.get::<_,i64>(4)?}))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
    Ok(Json(paged(items,total,page,per_page)))
}
#[derive(Deserialize)]
struct ExpenseInput { date:String, category:String, description:String, amount:i64 }
async fn create_expense(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<ExpenseInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin","bendahara"])?;
    if clean(&input.description).is_empty() { return Err(bad("Keterangan dan nominal pengeluaran wajib benar.")); }
    if !valid_amount(input.amount) { return Err(amount_error()); }
    check_len("Kategori pengeluaran", &input.category, 50)?;
    check_len("Keterangan pengeluaran", &input.description, 300)?;
    if clean(&input.category).is_empty() { return Err(bad("Kategori pengeluaran wajib diisi.")); }
    let Some(date)=parse_date(&input.date) else { return Err(bad("Tanggal pengeluaran tidak valid. Gunakan tanggal sungguhan, contoh 2026-12-10.")); };
    if date>today() { return Err(bad("Tanggal pengeluaran tidak boleh di masa depan.")); }
    let db=lock_db(&state);
    db.execute("INSERT INTO expenses(date,category,description,amount,created_by,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
        params![clean(&input.date),clean(&input.category),clean(&input.description),input.amount,user.id,now_str()]).map_err(db_err)?;
    Ok(Json(json!({"id":db.last_insert_rowid()})))
}
async fn delete_expense(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin","bendahara"])?;
    let db=lock_db(&state);
    let changed=db.execute("DELETE FROM expenses WHERE id=?1",params![id]).map_err(db_err)?;
    if changed==0 { return Err(not_found()); }
    Ok(Json(json!({"ok":true})))
}
async fn finance_summary(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin","bendahara"])?;
    let month=q.get("month").cloned().filter(|v|!v.is_empty()).unwrap_or_else(current_period);
    check_month_param(&month)?;
    let db=lock_db(&state);
    let income=sum_i64(&db,"SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE status='lunas' AND substr(paid_at,1,7)=?1",&[&month]);
    let expense=sum_i64(&db,"SELECT SUM(CAST(amount AS REAL)) FROM expenses WHERE substr(date,1,7)=?1",&[&month]);
    let arrears=sum_i64(&db,"SELECT SUM(CAST(amount AS REAL)) FROM bills WHERE status IN ('belum','menunggu')",&[]);
    Ok(Json(json!({"month":month,"income":income,"expense":expense,"balance":income.saturating_sub(expense),"arrears":arrears})))
}
fn csv_escape(v:&str)->String{
    // Cegah formula injection saat CSV dibuka di spreadsheet:
    // sel yang diawali karakter formula diberi awalan apostrof.
    let trimmed=v.trim_start_matches([' ', '\t', '\r', '\n']);
    let safe=if trimmed.starts_with(['=', '+', '-', '@', '|', '%']) {
        format!("'{v}")
    } else {
        v.to_string()
    };
    format!("\"{}\"",safe.replace('"',"\"\""))
}
async fn finance_csv(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> ApiResult<Response> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin","bendahara"])?;
    let month=q.get("month").cloned().filter(|v|!v.is_empty()).unwrap_or_else(current_period);
    check_month_param(&month)?;
    let db=lock_db(&state);
    let mut out=String::from("tanggal,jenis,kategori,keterangan,nominal\n");
    {
        let mut stmt=db.prepare("SELECT substr(b.paid_at,1,10),'pemasukan','Iuran','Iuran '||h.block||' No. '||h.number||' periode '||b.period,b.amount FROM bills b JOIN houses h ON h.id=b.house_id WHERE b.status='lunas' AND substr(b.paid_at,1,7)=?1 ORDER BY b.paid_at").map_err(db_err)?;
        let rows:Vec<(String,String,String,String,i64)>=stmt.query_map(params![month],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
        for r in rows { out.push_str(&format!("{},{},{},{},{}\n",csv_escape(&r.0),csv_escape(&r.1),csv_escape(&r.2),csv_escape(&r.3),r.4)); }
    }
    {
        let mut stmt=db.prepare("SELECT date,'pengeluaran',category,description,amount FROM expenses WHERE substr(date,1,7)=?1 ORDER BY date").map_err(db_err)?;
        let rows:Vec<(String,String,String,String,i64)>=stmt.query_map(params![month],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
        for r in rows { out.push_str(&format!("{},{},{},{},{}\n",csv_escape(&r.0),csv_escape(&r.1),csv_escape(&r.2),csv_escape(&r.3),r.4)); }
    }
    Ok(([(header::CONTENT_TYPE,"text/csv; charset=utf-8"),(header::CONTENT_DISPOSITION,&format!("attachment; filename=\"keuangan-hunara-{month}.csv\""))],out).into_response())
}

// ---------- Impor, foto rumah, pencarian ----------
/// Deteksi pemisah dari baris pertama di luar tanda kutip:
/// Excel Indonesia sering memakai titik koma.
fn detect_csv_delimiter(text: &str) -> char {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let mut commas = 0;
    let mut semis = 0;
    let mut quoted = false;
    for c in first.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => commas += 1,
            ';' if !quoted => semis += 1,
            _ => {}
        }
    }
    if semis > commas { ';' } else { ',' }
}

/// Parser CSV sungguhan: tanda kutip, kutip ganda, pemisah di dalam kutip,
/// dan baris baru di dalam kutip ditangani dengan benar.
fn parse_csv(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.trim().is_empty() {
            quoted = true;
            field.clear();
        } else if c == delimiter {
            row.push(field.trim().to_string());
            field = String::new();
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(field.trim().to_string());
            field = String::new();
            if row.iter().any(|v| !v.is_empty()) {
                rows.push(row);
            }
            row = Vec::new();
        } else {
            field.push(c);
        }
    }
    row.push(field.trim().to_string());
    if row.iter().any(|v| !v.is_empty()) {
        rows.push(row);
    }
    rows
}

#[derive(Deserialize)]
struct ImportInput { csv:String }
async fn import_residents(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<ImportInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin"])?;
    if input.csv.len() > 2_000_000 { return Err(bad("File CSV terlalu besar (maksimal sekitar 2 MB).")); }
    let delimiter = detect_csv_delimiter(&input.csv);
    let rows = parse_csv(&input.csv, delimiter);
    if rows.len() > 5000 { return Err(bad("File CSV terlalu banyak baris (maksimal 5000).")); }
    let db=lock_db(&state);
    let mut created=0; let mut skipped=0; let mut errors:Vec<String>=Vec::new();
    let mut seen: std::collections::HashSet<(i64,String)> = std::collections::HashSet::new();
    for (idx,cols) in rows.iter().enumerate() {
        let line_no = idx + 1;
        if idx==0 && cols.get(0).map(|v|v.to_lowercase().contains("nama")).unwrap_or(false){continue;}
        if cols.len()<3 { skipped+=1; errors.push(format!("Baris {line_no} kurang kolom (perlu nama, blok, nomor).")); continue; }
        // format: nama,blok,nomor,telepon,status
        let name = clean(&cols[0]);
        if name.is_empty(){ skipped+=1; errors.push(format!("Baris {line_no} nama kosong.")); continue; }
        if name.chars().count() > 100 { skipped+=1; errors.push(format!("Baris {line_no} nama terlalu panjang (maksimal 100 karakter).")); continue; }
        let house:Option<i64>=db.query_row("SELECT id FROM houses WHERE upper(block)=upper(?1) AND number=?2",params![cols[1],cols[2]],|r|r.get(0)).optional().map_err(db_err)?;
        let Some(house_id)=house else { skipped+=1; errors.push(format!("Baris {line_no} rumah Blok {} No. {} tidak ditemukan.",cols[1],cols[2])); continue; };
        let phone=cols.get(3).cloned().unwrap_or_default();
        let status_raw=cols.get(4).map(|v|v.to_lowercase()).unwrap_or_default();
        let status=if status_raw.is_empty() { "pemilik".to_string() }
            else if status_raw=="pemilik"||status_raw=="penyewa" { status_raw }
            else { skipped+=1; errors.push(format!("Baris {line_no} status \"{}\" tidak dikenal (pemilik/penyewa).", cols[4])); continue; };
        // Duplikat: nama sama di rumah yang sama, baik sudah ada di data
        // maupun muncul dua kali di file yang sama.
        let key=(house_id, normalize_person_name(&name));
        if resident_duplicate(&db, house_id, &name, -1) || seen.contains(&key) {
            skipped+=1;
            errors.push(format!("Baris {line_no} duplikat: {name} sudah tercatat di Blok {} No. {}.",cols[1],cols[2]));
            continue;
        }
        match db.execute("INSERT INTO residents(name,house_id,phone,status) VALUES(?1,?2,?3,?4)",params![name,house_id,clean(&phone),status]){
            Ok(_)=>{created+=1;seen.insert(key);sync_house_status(&db,house_id);}
            Err(_)=>{skipped+=1;errors.push(format!("Baris {line_no} gagal disimpan."));}
        }
    }
    Ok(Json(json!({"created":created,"skipped":skipped,"errors":errors,"message":format!("{created} penghuni diimpor, {skipped} baris dilewati.")})))
}
#[derive(Deserialize)]
struct PhotoInput { photo_data:String }
async fn house_photo(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Json(input): Json<PhotoInput>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?; require_role(&user,&["admin"])?;
    if !input.photo_data.is_empty() && !valid_image_data(&input.photo_data){return Err(bad("Foto harus PNG, JPG, atau WebP yang utuh di bawah sekitar 2 MB."));}
    let db=lock_db(&state);
    let changed=db.execute("UPDATE houses SET photo_data=?1 WHERE id=?2",params![if input.photo_data.is_empty(){None}else{Some(input.photo_data)},id]).map_err(db_err)?;
    if changed==0{return Err(not_found());}
    Ok(Json(json!({"ok":true})))
}
async fn global_search(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> ApiResult<Json<Value>> {
    let user=auth_user(&state,&headers)?;
    let term=q.get("q").cloned().unwrap_or_default();
    if clean(&term).len()<2 { return Ok(Json(json!({"items":[]}))); }
    let like=like_pattern(&term);
    let own=if user.role=="warga"{user.house_id.unwrap_or(-1)}else{-1};
    let db=lock_db(&state);
    let mut items:Vec<Value>=Vec::new();
    let mut add=|kind:&str,title:String,subtitle:String,page:&str| items.push(json!({"kind":kind,"title":title,"subtitle":subtitle,"page":page}));
    {
        let mut stmt=db.prepare("SELECT block,number,status FROM houses WHERE (?2=-1 OR id=?2) AND (block LIKE ?1 ESCAPE '\\' OR number LIKE ?1 ESCAPE '\\' OR notes LIKE ?1 ESCAPE '\\' OR ('Blok '||block||' No. '||number) LIKE ?1 ESCAPE '\\') LIMIT 5").map_err(db_err)?;
        let rows:Vec<(String,String,String)>=stmt.query_map(params![like,own],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
        for r in rows{add("Rumah",format!("Blok {} No. {}",r.0,r.1),r.2,"rumah");}
    }
    {
        let mut stmt=db.prepare("SELECT r.name,'Blok '||h.block||' No. '||h.number FROM residents r JOIN houses h ON h.id=r.house_id WHERE (?2=-1 OR r.house_id=?2) AND (r.name LIKE ?1 ESCAPE '\\' OR r.phone LIKE ?1 ESCAPE '\\') LIMIT 5").map_err(db_err)?;
        let rows:Vec<(String,String)>=stmt.query_map(params![like,own],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
        for r in rows{add("Penghuni",r.0,r.1,"penghuni");}
    }
    {
        let mut stmt=db.prepare("SELECT title,body FROM announcements WHERE title LIKE ?1 ESCAPE '\\' OR body LIKE ?1 ESCAPE '\\' ORDER BY id DESC LIMIT 5").map_err(db_err)?;
        let rows:Vec<(String,String)>=stmt.query_map(params![like],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
        for r in rows{add("Pengumuman",r.0,r.1,"pengumuman");}
    }
    {
        let mut stmt=db.prepare("SELECT plate,owner_name FROM vehicles WHERE (?2=-1 OR house_id=?2) AND (plate LIKE ?1 ESCAPE '\\' OR owner_name LIKE ?1 ESCAPE '\\' OR brand LIKE ?1 ESCAPE '\\') LIMIT 5").map_err(db_err)?;
        let rows:Vec<(String,String)>=stmt.query_map(params![like,own],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
        for r in rows{add("Kendaraan",r.0,r.1,"kendaraan");}
    }
    if user.role!="warga" {
        let mut stmt=db.prepare("SELECT name,purpose FROM guests WHERE name LIKE ?1 ESCAPE '\\' OR plate LIKE ?1 ESCAPE '\\' LIMIT 5").map_err(db_err)?;
        let rows:Vec<(String,String)>=stmt.query_map(params![like],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
        for r in rows{add("Tamu",r.0,r.1,"kendaraan");}
    }
    {
        let mut stmt=db.prepare("SELECT name,description FROM facilities WHERE name LIKE ?1 ESCAPE '\\' OR description LIKE ?1 ESCAPE '\\' LIMIT 5").map_err(db_err)?;
        let rows:Vec<(String,String)>=stmt.query_map(params![like],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db_err)?.filter_map(|r|r.ok()).collect();
        for r in rows{add("Fasilitas",r.0,r.1,"fasilitas");}
    }
    Ok(Json(json!({"items":items})))
}


// ---------- Database dan data contoh ----------

fn init_db(path: &str) -> Connection {
    if let Some(parent) = std::path::Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let conn = Connection::open(path).expect("buka database SQLite");
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS houses (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             block TEXT NOT NULL,
             number TEXT NOT NULL,
             status TEXT NOT NULL DEFAULT 'kosong',
             notes TEXT NOT NULL DEFAULT '',
             UNIQUE(block, number)
         );
         CREATE TABLE IF NOT EXISTS residents (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             name TEXT NOT NULL,
             house_id INTEGER NOT NULL REFERENCES houses(id),
             phone TEXT NOT NULL DEFAULT '',
             status TEXT NOT NULL DEFAULT 'pemilik'
         );
         CREATE TABLE IF NOT EXISTS users (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             username TEXT NOT NULL UNIQUE,
             password_hash TEXT NOT NULL,
             name TEXT NOT NULL,
             role TEXT NOT NULL,
             house_id INTEGER REFERENCES houses(id)
         );
         CREATE TABLE IF NOT EXISTS sessions (
             token_hash TEXT PRIMARY KEY,
             user_id INTEGER NOT NULL REFERENCES users(id),
             expires_at TEXT NOT NULL,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS bills (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             house_id INTEGER NOT NULL REFERENCES houses(id),
             period TEXT NOT NULL,
             amount INTEGER NOT NULL,
             status TEXT NOT NULL DEFAULT 'belum',
             due_date TEXT NOT NULL DEFAULT '',
             paid_at TEXT,
             payment_method TEXT,
             notes TEXT NOT NULL DEFAULT '',
             UNIQUE(house_id, period)
         );
         CREATE TABLE IF NOT EXISTS announcements (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             title TEXT NOT NULL,
             body TEXT NOT NULL,
             created_by INTEGER REFERENCES users(id),
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS reports (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             user_id INTEGER REFERENCES users(id),
             house_id INTEGER REFERENCES houses(id),
             title TEXT NOT NULL,
             body TEXT NOT NULL,
             category TEXT NOT NULL DEFAULT 'Umum',
             status TEXT NOT NULL DEFAULT 'baru',
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS schedules (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             title TEXT NOT NULL,
             kind TEXT NOT NULL DEFAULT 'kegiatan',
             date TEXT NOT NULL,
             time TEXT NOT NULL DEFAULT '',
             location TEXT NOT NULL DEFAULT '',
             pic TEXT NOT NULL DEFAULT '',
             notes TEXT NOT NULL DEFAULT ''
         );",
    )
    .expect("buat tabel");
    migrate(&conn);
    seed_if_empty(&conn);
    seed_example_users(&conn);
    conn
}


fn ensure_column(conn:&Connection, table:&str, column:&str, ddl:&str){
    let mut stmt=conn.prepare(&format!("PRAGMA table_info({table})")).expect("pragma");
    let cols:Vec<String>=stmt.query_map([],|r|r.get::<_,String>(1)).map(|rows|rows.filter_map(|r|r.ok()).collect()).unwrap_or_default();
    drop(stmt);
    if !cols.iter().any(|c|c==column){
        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {ddl}"),[]).expect("tambah kolom");
    }
}
fn migrate(conn:&Connection){
    ensure_column(conn,"users","active","active INTEGER NOT NULL DEFAULT 1");
    ensure_column(conn,"users","is_demo","is_demo INTEGER NOT NULL DEFAULT 0");
    ensure_column(conn,"users","reset_code_hash","reset_code_hash TEXT");
    ensure_column(conn,"users","reset_expires","reset_expires TEXT");
    ensure_column(conn,"users","must_change_password","must_change_password INTEGER NOT NULL DEFAULT 0");
    ensure_column(conn,"users","recovery_code_hash","recovery_code_hash TEXT");
    ensure_column(conn,"houses","photo_data","photo_data TEXT");
    ensure_column(conn,"users","avatar_data","avatar_data TEXT");
    let _ = conn.execute_batch("CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);");
    // Sekali jalan: foto profil Admin Pengelola memakai logo Hunara.
    // Penanda mencegah logo dipasang lagi bila admin kemudian mengganti
    // atau menghapus foto profilnya sendiri. Pengguna lain tidak diubah.
    let admin_logo_avatar: i64 = conn.query_row("SELECT COUNT(*) FROM settings WHERE key='admin_logo_avatar_v1'", [], |r| r.get(0)).unwrap_or(0);
    if admin_logo_avatar == 0 {
        let _ = conn.execute(
            "UPDATE users SET avatar_data=?1 WHERE username='admin' AND role='admin'",
            params![admin_logo_avatar_data()],
        );
        let _ = conn.execute("INSERT OR IGNORE INTO settings(key,value) VALUES('admin_logo_avatar_v1','1')", []);
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS login_attempts (
           key TEXT PRIMARY KEY, failures INTEGER NOT NULL DEFAULT 0,
           locked_until TEXT, updated_at TEXT NOT NULL DEFAULT '');
         CREATE TABLE IF NOT EXISTS notifications (
           id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL REFERENCES users(id),
           kind TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL,
           is_read INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS payments (
           id INTEGER PRIMARY KEY AUTOINCREMENT, bill_id INTEGER NOT NULL REFERENCES bills(id),
           user_id INTEGER REFERENCES users(id), amount INTEGER NOT NULL, method TEXT NOT NULL,
           proof_data TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '',
           status TEXT NOT NULL DEFAULT 'menunggu', created_at TEXT NOT NULL,
           reviewed_by INTEGER REFERENCES users(id), reviewed_at TEXT);
         CREATE TABLE IF NOT EXISTS vehicles (
           id INTEGER PRIMARY KEY AUTOINCREMENT, house_id INTEGER NOT NULL REFERENCES houses(id),
           plate TEXT NOT NULL UNIQUE, kind TEXT NOT NULL DEFAULT 'Mobil', brand TEXT NOT NULL DEFAULT '',
           owner_name TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '');
         CREATE TABLE IF NOT EXISTS guests (
           id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
           house_id INTEGER NOT NULL REFERENCES houses(id), purpose TEXT NOT NULL DEFAULT '',
           plate TEXT NOT NULL DEFAULT '', check_in TEXT NOT NULL, check_out TEXT);
         CREATE TABLE IF NOT EXISTS facilities (
           id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
           description TEXT NOT NULL DEFAULT '', capacity INTEGER NOT NULL DEFAULT 0,
           active INTEGER NOT NULL DEFAULT 1);
         CREATE TABLE IF NOT EXISTS bookings (
           id INTEGER PRIMARY KEY AUTOINCREMENT, facility_id INTEGER NOT NULL REFERENCES facilities(id),
           user_id INTEGER NOT NULL REFERENCES users(id), house_id INTEGER REFERENCES houses(id),
           title TEXT NOT NULL, date TEXT NOT NULL, start_time TEXT NOT NULL, end_time TEXT NOT NULL,
           status TEXT NOT NULL DEFAULT 'aktif', created_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS expenses (
           id INTEGER PRIMARY KEY AUTOINCREMENT, date TEXT NOT NULL, category TEXT NOT NULL,
           description TEXT NOT NULL, amount INTEGER NOT NULL,
           created_by INTEGER REFERENCES users(id), created_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS report_attachments (
           report_id INTEGER PRIMARY KEY REFERENCES reports(id) ON DELETE CASCADE,
           name TEXT NOT NULL, mime TEXT NOT NULL, size INTEGER NOT NULL,
           data BLOB NOT NULL, created_at TEXT NOT NULL DEFAULT '');"
    ).expect("migrasi tabel baru");
    ensure_column(conn,"bookings","participants","participants INTEGER NOT NULL DEFAULT 1");
    // Sekali jalan: sistem kini mulai dari satu admin saja. Akun contoh lama
    // bendahara/warga/warga2 dihapus; pengguna yang dibuat admin sesudah
    // migrasi ini tidak ikut terhapus karena penanda di bawah.
    let migrated: i64 = conn.query_row("SELECT COUNT(*) FROM settings WHERE key='single_admin_v1'", [], |r| r.get(0)).unwrap_or(0);
    if migrated == 0 {
        let _ = conn.execute_batch(
            "DELETE FROM sessions WHERE user_id IN (SELECT id FROM users WHERE username IN ('bendahara','warga','warga2'));
             DELETE FROM notifications WHERE user_id IN (SELECT id FROM users WHERE username IN ('bendahara','warga','warga2'));
             DELETE FROM bookings WHERE user_id IN (SELECT id FROM users WHERE username IN ('bendahara','warga','warga2'));
             UPDATE reports SET user_id=NULL WHERE user_id IN (SELECT id FROM users WHERE username IN ('bendahara','warga','warga2'));
             UPDATE payments SET user_id=NULL WHERE user_id IN (SELECT id FROM users WHERE username IN ('bendahara','warga','warga2'));
             UPDATE payments SET reviewed_by=NULL WHERE reviewed_by IN (SELECT id FROM users WHERE username IN ('bendahara','warga','warga2'));
             UPDATE announcements SET created_by=NULL WHERE created_by IN (SELECT id FROM users WHERE username IN ('bendahara','warga','warga2'));
             UPDATE expenses SET created_by=NULL WHERE created_by IN (SELECT id FROM users WHERE username IN ('bendahara','warga','warga2'));
             DELETE FROM users WHERE username IN ('bendahara','warga','warga2');
             UPDATE users SET is_demo=0, active=1 WHERE username='admin';
             DELETE FROM settings WHERE key='demo_enabled';
             INSERT OR IGNORE INTO settings(key,value) VALUES('single_admin_v1','1');"
        );
    }
    // Keamanan v2: status rumah disinkronkan dengan penghuni, jam jadwal
    // dibakukan, dan admin yang masih memakai kata sandi awal bawaan
    // dipaksa menggantinya pada masuk berikutnya.
    let _ = conn.execute(
        "UPDATE houses SET status = CASE WHEN EXISTS(SELECT 1 FROM residents WHERE house_id = houses.id) \
         THEN 'dihuni' ELSE 'kosong' END",
        [],
    );
    let _ = conn.execute(
        "UPDATE schedules SET time = replace(time, '.', ':') WHERE time LIKE '__.__'",
        [],
    );
    let security_v2: i64 = conn.query_row("SELECT COUNT(*) FROM settings WHERE key='security_v2'", [], |r| r.get(0)).unwrap_or(0);
    if security_v2 == 0 {
        let admin_hash: Option<String> = conn
            .query_row("SELECT password_hash FROM users WHERE username='admin'", [], |r| r.get(0))
            .optional()
            .unwrap_or(None);
        if let Some(hash) = admin_hash {
            if verify_password("admin123", &hash) {
                let _ = conn.execute(
                    "UPDATE users SET must_change_password=1 WHERE username='admin'",
                    [],
                );
            }
        }
        let _ = conn.execute("INSERT OR IGNORE INTO settings(key,value) VALUES('security_v2','1')", []);
    }
}

// Lima pengguna contoh di luar admin agar sistem bisa langsung dicoba:
// satu bendahara dan empat warga yang dikaitkan ke rumah Blok A No. 1-4
// beserta penghuni dan tagihan iuran bulan ini serta bulan lalu. Semua
// memakai kata sandi awal yang sama dan wajib diganti saat pertama masuk.
// Penanda settings (kunci lama example_users_v1 dipertahankan agar database
// yang sudah pernah berjalan tidak memunculkan pengguna contoh lagi)
// membuat seed ini hanya berjalan sekali, jadi pengguna contoh yang
// dihapus admin tidak muncul lagi saat server dijalankan ulang. Tidak ada
// data contoh lain yang dibuat: pengumuman, laporan, jadwal, kendaraan,
// tamu, fasilitas, pemesanan, pengeluaran, pembayaran, dan notifikasi
// mulai kosong.
fn seed_example_users(conn: &Connection) {
    let done: i64 = conn
        .query_row("SELECT COUNT(*) FROM settings WHERE key='example_users_v1'", [], |r| r.get(0))
        .unwrap_or(0);
    if done > 0 {
        return;
    }
    let initial_password = "hunara123";
    // Bendahara contoh, tidak dikaitkan ke rumah.
    let _ = conn.execute(
        "INSERT OR IGNORE INTO users (username, password_hash, name, role, house_id, active, is_demo, must_change_password) \
         VALUES ('ratna.puspita', ?1, 'Ratna Puspita', 'bendahara', NULL, 1, 0, 1)",
        params![hash_password(initial_password)],
    );
    // Warga contoh: nama pengguna, nama, blok, nomor, telepon, status
    // penghuni, dan status iuran bulan ini serta bulan lalu.
    let warga: [(&str, &str, &str, &str, &str, &str, bool, bool); 4] = [
        ("budi.santoso", "Budi Santoso", "A", "1", "081200000001", "pemilik", true, true),
        ("siti.rahmawati", "Siti Rahmawati", "A", "2", "081200000002", "pemilik", true, true),
        ("andi.pratama", "Andi Pratama", "A", "3", "081200000003", "penyewa", false, false),
        ("dewi.lestari", "Dewi Lestari", "A", "4", "081200000004", "pemilik", true, true),
    ];
    let period = current_period();
    let prev_period = shift_period(&period, -1);
    for (username, name, block, number, phone, resident_status, paid_now, paid_prev) in warga {
        // Rumah contoh dibuat bila belum ada.
        let house_id: i64 = match conn
            .query_row(
                "SELECT id FROM houses WHERE block=?1 AND number=?2",
                params![block, number],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None)
        {
            Some(id) => id,
            None => {
                let _ = conn.execute(
                    "INSERT INTO houses (block, number, status, notes) VALUES (?1, ?2, 'dihuni', '')",
                    params![block, number],
                );
                conn.last_insert_rowid()
            }
        };
        // Penghuni contoh dibuat bila belum ada di rumah itu.
        let resident_exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM residents WHERE house_id=?1 AND name=?2",
                params![house_id, name],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if resident_exists == 0 {
            let _ = conn.execute(
                "INSERT INTO residents (name, house_id, phone, status) VALUES (?1, ?2, ?3, ?4)",
                params![name, house_id, phone, resident_status],
            );
        }
        let _ = conn.execute(
            "INSERT OR IGNORE INTO users (username, password_hash, name, role, house_id, active, is_demo, must_change_password) \
             VALUES (?1, ?2, ?3, 'warga', ?4, 1, 0, 1)",
            params![username, hash_password(initial_password), name, house_id],
        );
        // Tagihan iuran contoh bulan ini dan bulan lalu bila belum ada,
        // sebagian lunas dan sebagian belum agar dashboard hidup.
        for (bill_period, paid, method) in [
            (period.as_str(), paid_now, "Transfer"),
            (prev_period.as_str(), paid_prev, "Tunai"),
        ] {
            let bill_exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM bills WHERE house_id=?1 AND period=?2",
                    params![house_id, bill_period],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if bill_exists == 0 {
                let _ = conn.execute(
                    "INSERT INTO bills (house_id, period, amount, status, due_date, paid_at, payment_method, notes) \
                     VALUES (?1, ?2, 150000, ?3, ?4, ?5, ?6, '')",
                    params![
                        house_id,
                        bill_period,
                        if paid { "lunas" } else { "belum" },
                        format!("{bill_period}-10"),
                        if paid { Some(now_str()) } else { None },
                        if paid { Some(method) } else { None }
                    ],
                );
            }
        }
    }
    // Status rumah mengikuti penghuni.
    let _ = conn.execute(
        "UPDATE houses SET status = CASE WHEN EXISTS(SELECT 1 FROM residents WHERE house_id = houses.id) \
         THEN 'dihuni' ELSE 'kosong' END",
        [],
    );
    let _ = conn.execute(
        "INSERT OR IGNORE INTO settings(key,value) VALUES('example_users_v1','1')",
        [],
    );
}

fn shift_period(period: &str, delta_months: i64) -> String {
    let year: i64 = period[0..4].parse().unwrap_or(2026);
    let month: i64 = period[5..7].parse().unwrap_or(1);
    let total = year * 12 + (month - 1) + delta_months;
    format!("{:04}-{:02}", total / 12, total % 12 + 1)
}

fn seed_if_empty(conn: &Connection) {
    let users: i64 = conn
        .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
        .unwrap_or(0);
    if users > 0 {
        return;
    }
    println!("Database masih kosong, membuat akun admin awal Hunara Residence...");

    // Satu akun awal untuk instalasi baru: admin pengelola dengan kata
    // sandi awal admin123 yang wajib diganti saat pertama masuk. Lima
    // pengguna contoh di luar admin (bendahara dan warga) beserta rumah,
    // penghuni, dan tagihannya dibuat oleh seed_example_users. Admin yang
    // sudah ada di database lama tidak pernah diubah oleh seed ini.
    conn.execute(
        "INSERT INTO users (username, password_hash, name, role, house_id, active, is_demo, must_change_password, avatar_data) VALUES ('admin', ?1, 'Admin Pengelola', 'admin', NULL, 1, 0, 1, ?2)",
        params![hash_password("admin123"), admin_logo_avatar_data()],
    )
    .expect("seed admin");
    println!("Akun admin awal selesai dibuat.");
}

// ---------- Server ----------

#[tokio::main]
async fn main() {
    let db_path = std::env::var("DATABASE_PATH").unwrap_or_else(|_| "data/hunara.db".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);

    let state = AppState {
        db: Arc::new(Mutex::new(init_db(&db_path))),
    };

    let api = Router::new()
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .route("/dashboard", get(dashboard))
        .route("/houses", get(list_houses).post(create_house))
        .route("/houses/options", get(list_house_options))
        .route("/houses/{id}", put(update_house).delete(delete_house))
        .route("/residents", get(list_residents).post(create_resident))
        .route("/residents/{id}", put(update_resident).delete(delete_resident))
        .route("/bills", get(list_bills).post(create_bill))
        .route("/bills/generate", post(generate_bills))
        .route("/bills/{id}", delete(delete_bill))
        .route("/bills/{id}/pay", post(pay_bill))
        .route("/bills/{id}/unpay", post(unpay_bill))
        .route("/announcements", get(list_announcements).post(create_announcement))
        .route("/announcements/{id}", delete(delete_announcement))
        .route("/reports", get(list_reports).post(create_report))
        .route("/reports/{id}", put(update_report).delete(delete_report))
        .route("/reports/{id}/status", patch(update_report_status))
        .route("/reports/{id}/attachment", get(get_report_attachment))
        .route("/schedules", get(list_schedules).post(create_schedule))
        .route("/schedules/{id}", put(update_schedule).delete(delete_schedule))
        .route("/account/change-password", post(change_password))
        .route("/account/recovery-code", post(regenerate_recovery_code))
        .route("/account/avatar", post(upload_my_avatar).delete(delete_my_avatar))
        .route("/auth/forgot", post(forgot_password))
        .route("/auth/reset", post(reset_password))
        .route("/admin/users", get(list_users).post(create_user))
        .route("/admin/users/{id}", patch(update_user_admin).delete(delete_user_admin))
        .route("/admin/users/{id}/reset-code", post(make_reset_code))
        .route(
            "/admin/users/{id}/avatar",
            post(upload_user_avatar_admin).delete(delete_user_avatar_admin),
        )
        .route("/notifications", get(list_notifications))
        .route("/notifications/read", post(read_notifications))
        .route("/notifications/{id}/read", post(read_notification))
        .route("/bills/{id}/proof", post(upload_proof))
        .route("/payments", get(list_payments))
        .route("/payments/{id}/verify", post(verify_payment))
        .route("/vehicles", get(list_vehicles).post(create_vehicle))
        .route("/vehicles/{id}", delete(delete_vehicle))
        .route("/guests", get(list_guests).post(create_guest))
        .route("/guests/{id}/checkout", post(checkout_guest))
        .route("/facilities", get(list_facilities).post(create_facility))
        .route("/bookings", get(list_bookings).post(create_booking))
        .route("/bookings/{id}/cancel", post(cancel_booking))
        .route("/expenses", get(list_expenses).post(create_expense))
        .route("/expenses/{id}", delete(delete_expense))
        .route("/finance/summary", get(finance_summary))
        .route("/finance/export.csv", get(finance_csv))
        .route("/residents/import", post(import_residents))
        .route("/houses/{id}/photo", post(house_photo))
        .route("/search", get(global_search))
        // Cukup untuk lampiran laporan 5 MB yang terkirim sebagai base64
        // (sekitar 7 MB) plus isi JSON lainnya.
        .layer(DefaultBodyLimit::max(8_000_000))
        .with_state(state);

    // Frontend hasil build Vite disajikan dari frontend/dist.
    let frontend = ServeDir::new("frontend/dist")
        .not_found_service(ServeFile::new("frontend/dist/index.html"));

    // CORS dibatasi ke asal lokal untuk mode pengembangan frontend.
    // Pemakaian normal satu asal (frontend disajikan server ini) tidak
    // membutuhkan CORS sama sekali.
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list([
            HeaderValue::from_static("http://localhost:5173"),
            HeaderValue::from_static("http://127.0.0.1:5173"),
            HeaderValue::from_static("http://localhost:8080"),
            HeaderValue::from_static("http://127.0.0.1:8080"),
        ]))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);
    let app = Router::new()
        .nest("/api", api)
        .fallback_service(frontend)
        .layer(cors);

    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind port");
    println!("Hunara Residence berjalan di http://localhost:{port}");
    println!("Database SQLite: {db_path}");
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .expect("jalankan server");
}
