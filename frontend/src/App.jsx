import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import logoUrl from './assets/logo.png'

const API = '/api'

function getToken() {
  return localStorage.getItem('hunara_token') || ''
}

// Penanda popup selamat datang dalam satu sesi tab (sessionStorage):
// "pending:<id>" ditulis saat login berhasil, berubah menjadi
// "shown:<id>" begitu popup benar-benar tampil di dashboard, dan
// dihapus saat logout. Refresh atau pindah halaman tidak memunculkan
// popup lagi; login berikutnya memunculkannya kembali.
const WELCOME_KEY = 'hunara_welcome'

function welcomeMarker() {
  try { return sessionStorage.getItem(WELCOME_KEY) || '' } catch { return '' }
}

function setWelcomeMarker(value) {
  try {
    if (value) sessionStorage.setItem(WELCOME_KEY, value)
    else sessionStorage.removeItem(WELCOME_KEY)
  } catch { /* sessionStorage tidak tersedia: popup cukup sekali per muat halaman */ }
}

async function api(path, options = {}) {
  const res = await fetch(API + path, {
    ...options,
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${getToken()}`,
      ...(options.headers || {})
    }
  })
  const data = await res.json().catch(() => ({}))
  if (!res.ok) throw new Error(data.error || 'Terjadi kesalahan. Coba lagi.')
  return data
}

const rupiah = (n) => 'Rp' + Number(n || 0).toLocaleString('id-ID')

// Nominal ringkas untuk label grafik, contoh Rp1,2 jt.
function rupiahCompact(n) {
  const v = Number(n || 0)
  if (v >= 1000000) return 'Rp' + (v / 1000000).toLocaleString('id-ID', { maximumFractionDigits: 1 }) + ' jt'
  if (v >= 1000) return 'Rp' + Math.round(v / 1000).toLocaleString('id-ID') + ' rb'
  return rupiah(v)
}

// Tema tampilan: pilihan pengguna tersimpan di localStorage, bawaan
// mengikuti preferensi sistem. Atribut data-theme di <html> juga
// dipasang lebih dulu oleh skrip kecil di index.html agar tidak
// berkedip saat halaman dimuat.
const THEME_KEY = 'hunara_theme'

function initialTheme() {
  try {
    const saved = localStorage.getItem(THEME_KEY)
    if (saved === 'dark' || saved === 'light') return saved
  } catch { /* localStorage tidak tersedia */ }
  return window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches
    ? 'dark'
    : 'light'
}

// Saklar mode gelap hanya ada di kartu Tampilan pada halaman
// Akun Saya, tidak di login maupun header, sesuai permintaan
// pengguna. Pola barisnya sama di desktop, tablet, dan mobile.
function AppearanceCard({ theme, onToggle }) {
  const dark = theme === 'dark'
  return (
    <div className="card appearance-card">
      <h3>Tampilan</h3>
      <div className="appearance-row">
        <div className="appearance-text">
          <strong>Mode gelap</strong>
          <span className="muted">{dark ? 'Sedang aktif' : 'Sedang nonaktif'}</span>
        </div>
        <button
          type="button"
          className="theme-switch-btn"
          role="switch"
          aria-checked={dark}
          aria-label="Mode gelap"
          onClick={onToggle}
        >
          <span className={dark ? 'theme-switch on' : 'theme-switch'} aria-hidden="true">
            <span className="theme-switch-knob" />
          </span>
        </button>
      </div>
    </div>
  )
}

const MONTHS = ['Januari', 'Februari', 'Maret', 'April', 'Mei', 'Juni', 'Juli', 'Agustus', 'September', 'Oktober', 'November', 'Desember']

function periodLabel(period) {
  if (!period) return '-'
  const [y, m] = period.split('-')
  return `${MONTHS[Number(m) - 1] || m} ${y}`
}

function currentPeriod() {
  const d = new Date()
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}`
}

// Tanggal hari ini menurut waktu lokal pengguna (bukan UTC).
function localDateStr() {
  const d = new Date()
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

// Normalisasi nomor WhatsApp Indonesia ke awalan 62.
function waNumber(phone) {
  let digits = (phone || '').replace(/[^0-9]/g, '')
  if (digits.startsWith('62')) return digits
  if (digits.startsWith('0')) return '62' + digits.slice(1)
  if (digits.startsWith('8')) return '62' + digits
  return digits
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text)
    return true
  } catch {
    const ta = document.createElement('textarea')
    ta.value = text
    document.body.appendChild(ta)
    ta.select()
    let ok = false
    try { ok = document.execCommand('copy') } catch { ok = false }
    ta.remove()
    return ok
  }
}

// Panel kode (pemulihan/reset) yang tidak hilang sendiri: hanya tertutup
// bila pengguna menekan tombol tutup, dan ada tombol salin.
function CodePanel({ title, code, note, onClose }) {
  const [copied, setCopied] = useState(false)
  return (
    <div className="code-panel" role="alert">
      <strong>{title}</strong>
      <div className="code-row">
        <code>{code}</code>
        <button
          type="button"
          className="btn btn-primary btn-small"
          onClick={async () => setCopied(await copyText(code))}
        >
          {copied ? 'Tersalin' : 'Salin Kode'}
        </button>
      </div>
      {note && <p className="muted">{note}</p>}
      {onClose && (
        <button type="button" className="btn btn-ghost btn-small" onClick={onClose}>
          Saya Sudah Menyimpannya, Tutup
        </button>
      )}
    </div>
  )
}

function dateLabel(value) {
  if (!value) return '-'
  const d = new Date(value.replace(' ', 'T'))
  if (Number.isNaN(d.getTime())) return value
  return d.toLocaleDateString('id-ID', { day: 'numeric', month: 'long', year: 'numeric' })
}

const ROLE_LABEL = { admin: 'Admin Pengelola', bendahara: 'Bendahara', warga: 'Warga' }

function Icon({ name, size = 20 }) {
  const paths = {
    bell: <><path d="M18 8a6 6 0 0 0-12 0c0 7-3 8-3 8h18s-3-1-3-8" /><path d="M13.7 20a2 2 0 0 1-3.4 0" /></>,
    close: <><path d="M18 6 6 18" /><path d="m6 6 12 12" /></>,
    search: <><circle cx="11" cy="11" r="7" /><path d="m21 21-4.3-4.3" /></>,
    logout: <><path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" /><path d="m16 17 5-5-5-5" /><path d="M21 12H9" /></>,
    plus: <><path d="M12 5v14" /><path d="M5 12h14" /></>,
    grid: <><rect x="3" y="3" width="7" height="7" rx="1.5" /><rect x="14" y="3" width="7" height="7" rx="1.5" /><rect x="3" y="14" width="7" height="7" rx="1.5" /><rect x="14" y="14" width="7" height="7" rx="1.5" /></>,
    megaphone: <><path d="m3 11 18-5v12L3 14v-3z" /><path d="M11.6 16.8a3 3 0 1 1-5.8-1.6" /></>,
    wallet: <><path d="M21 12V7H5a2 2 0 0 1 0-4h14v4" /><path d="M3 5v14a2 2 0 0 0 2 2h16v-5" /><path d="M18 12a2 2 0 0 0 0 4h4v-4Z" /></>,
    chart: <><path d="M3 3v18h18" /><path d="M8 17V9" /><path d="M13 17V5" /><path d="M18 17v-7" /></>,
    home: <><path d="m3 10 9-7 9 7v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" /><path d="M9 22v-8h6v8" /></>,
    users: <><circle cx="9" cy="8" r="3.5" /><path d="M2.5 20a6.5 6.5 0 0 1 13 0" /><path d="M16 5.2a3.5 3.5 0 0 1 0 5.9" /><path d="M17.6 14.3A6.5 6.5 0 0 1 21.5 20" /></>,
    car: <><path d="M5 15.5 6.4 9.6A2 2 0 0 1 8.4 8h7.2a2 2 0 0 1 2 1.6L19 15.5" /><path d="M3 15.5h18V19h-2.2" /><path d="M3 19h2.2" /><circle cx="7.4" cy="17.8" r="1.7" /><circle cx="16.6" cy="17.8" r="1.7" /></>,
    clipboard: <><rect x="5" y="4" width="14" height="17" rx="2" /><path d="M9 4.5a3 3 0 0 1 6 0" /><path d="M9 12h6" /><path d="M9 16h4" /></>,
    calendar: <><rect x="3" y="5" width="18" height="16" rx="2" /><path d="M3 10h18" /><path d="M8 3v4" /><path d="M16 3v4" /></>,
    building: <><rect x="5" y="3" width="14" height="18" rx="1.5" /><path d="M9.5 21v-4h5v4" /><path d="M9 7h.01" /><path d="M15 7h.01" /><path d="M9 11h.01" /><path d="M15 11h.01" /></>,
    user: <><circle cx="12" cy="8" r="4" /><path d="M4 21a8 8 0 0 1 16 0" /></>,
    sun: <><circle cx="12" cy="12" r="4" /><path d="M12 2v2" /><path d="M12 20v2" /><path d="m4.9 4.9 1.4 1.4" /><path d="m17.7 17.7 1.4 1.4" /><path d="M2 12h2" /><path d="M20 12h2" /><path d="m6.3 17.7-1.4 1.4" /><path d="m19.1 4.9-1.4 1.4" /></>,
    moon: <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />,
    inbox: <><path d="M22 12h-6l-2 3h-4l-2-3H2" /><path d="M5.5 5.1 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.5-6.9A2 2 0 0 0 16.7 4H7.3a2 2 0 0 0-1.8 1.1z" /></>,
    check: <path d="M20 6 9 17l-5-5" />,
    image: <><rect x="3" y="5" width="18" height="14" rx="2" /><circle cx="8.5" cy="10" r="1.6" /><path d="m21 15-4.5-4.5L6 21" /></>,
    file: <><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" /><path d="M14 3v5h5" /></>,
    alert: <><path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z" /><path d="M12 9v4" /><path d="M12 17h.01" /></>
  }
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      {paths[name]}
    </svg>
  )
}

function Badge({ value }) {
  const map = {
    dihuni: ['Dihuni', 'ok'],
    kosong: ['Kosong', 'muted'],
    pemilik: ['Pemilik', 'ok'],
    penyewa: ['Penyewa', 'info'],
    lunas: ['Lunas', 'ok'],
    belum: ['Belum bayar', 'danger'],
    baru: ['Baru', 'warn'],
    diproses: ['Diproses', 'info'],
    selesai: ['Selesai', 'ok'],
    menunggu: ['Menunggu verifikasi', 'warn'],
    diterima: ['Diterima', 'ok'],
    dibatalkan: ['Dibatalkan', 'muted'],
    ditolak: ['Ditolak', 'danger'],
    ronda: ['Ronda', 'info'],
    kegiatan: ['Kegiatan', 'ok'],
    aktif: ['Aktif', 'ok'],
    nonaktif: ['Nonaktif', 'danger']
  }
  const [label, tone] = map[value] || [value, 'muted']
  return <span className={`badge badge-${tone}`}>{label}</span>
}

// Keadaan kosong yang seragam untuk semua daftar: ikon lembut,
// judul singkat, dan catatan penjelas bila perlu.
function EmptyState({ title, note, icon = 'inbox' }) {
  return (
    <div className="empty-state">
      <span className="empty-state-icon"><Icon name={icon} size={22} /></span>
      <strong>{title}</strong>
      {note && <p className="muted">{note}</p>}
    </div>
  )
}

function EmptyRow({ colSpan, title, note }) {
  return (
    <tr className="state-row">
      <td colSpan={colSpan}><EmptyState title={title} note={note} /></td>
    </tr>
  )
}

// Kerangka loading (skeleton) agar daftar tidak melompat saat data tiba.
function LoadingState({ label = 'Memuat data...' }) {
  return (
    <div className="loading-state" role="status" aria-label={label}>
      <span className="skeleton skeleton-line skeleton-w60" />
      <span className="skeleton skeleton-line" />
      <span className="skeleton skeleton-line skeleton-w80" />
      <span className="muted loading-label">{label}</span>
    </div>
  )
}

function LoadingRow({ colSpan, label }) {
  return (
    <tr className="state-row">
      <td colSpan={colSpan}><LoadingState label={label} /></td>
    </tr>
  )
}

const MAX_AVATAR_BYTES = 1024 * 1024
const AVATAR_TYPES = { 'image/jpeg': 'jpg', 'image/png': 'png', 'image/webp': 'webp' }

// Foto profil bila ada, inisial nama bila belum ada foto.
function Avatar({ name, src, size = '' }) {
  const initials = (name || '?').split(/\s+/).filter(Boolean).slice(0, 2)
    .map((w) => w[0]).join('').toUpperCase() || '?'
  if (src) {
    return (
      <span className={`profile-avatar ${size}`} aria-hidden="true">
        <img src={src} alt="" />
      </span>
    )
  }
  return <span className={`profile-avatar ${size}`} aria-hidden="true">{initials}</span>
}

// Baca file foto profil menjadi data URI, dengan pemeriksaan tipe dan
// ukuran di sisi peramban. Isi gambar tetap divalidasi server.
async function readAvatarFile(file) {
  if (!file) return null
  if (file.size > MAX_AVATAR_BYTES) {
    throw new Error('Foto profil terlalu besar. Maksimal 1 MB.')
  }
  const ext = (file.name.split('.').pop() || '').toLowerCase()
  const mime = AVATAR_TYPES[file.type] ? file.type
    : ext === 'jpg' || ext === 'jpeg' ? 'image/jpeg'
      : ext === 'png' ? 'image/png'
        : ext === 'webp' ? 'image/webp' : ''
  if (!mime) {
    throw new Error('Foto profil harus berupa gambar JPG, PNG, atau WebP yang valid.')
  }
  const dataUrl = await fileToDataUrl(file)
  return dataUrl.replace(/^data:[^;]*;base64,/, `data:${mime};base64,`)
}

// Semua rumah untuk dropdown, tanpa mentok batas pagination 100.
async function fetchHouseOptions() {
  const d = await api('/houses/options')
  return d.items || []
}

// Baca file gambar (bukti/foto rumah) menjadi data URI dengan tipe yang
// dibakukan. Keutuhan gambar tetap divalidasi server.
async function readImageFile(file, maxBytes = 2000000) {
  if (!file) return null
  if (file.size > maxBytes) {
    throw new Error('Gambar terlalu besar. Maksimal sekitar 2 MB.')
  }
  const ext = (file.name.split('.').pop() || '').toLowerCase()
  const mime = AVATAR_TYPES[file.type] ? file.type
    : ext === 'jpg' || ext === 'jpeg' ? 'image/jpeg'
      : ext === 'png' ? 'image/png'
        : ext === 'webp' ? 'image/webp' : ''
  if (!mime) {
    throw new Error('Gambar harus berupa JPG, PNG, atau WebP yang valid.')
  }
  const dataUrl = await fileToDataUrl(file)
  return dataUrl.replace(/^data:[^;]*;base64,/, `data:${mime};base64,`)
}

// Pemilih bulan berbahasa Indonesia (nama bulan selalu Bahasa Indonesia,
// tidak mengikuti bahasa peramban seperti input type=month).
function MonthPicker({ value, onChange, label = 'Periode' }) {
  const current = value || currentPeriod()
  const [year, month] = current.split('-')
  const nowYear = new Date().getFullYear()
  const years = []
  for (let y = Math.min(nowYear - 3, Number(year)); y <= Math.max(nowYear + 2, Number(year)); y++) years.push(y)
  return (
    <span className="month-picker">
      <span className="field-inline-label">{label}</span>
      <select
        value={month}
        aria-label={`${label}, bulan`}
        onChange={(e) => onChange(`${year}-${e.target.value}`)}
      >
        {MONTHS.map((name, i) => (
          <option key={name} value={String(i + 1).padStart(2, '0')}>{name}</option>
        ))}
      </select>
      <select
        value={year}
        aria-label={`${label}, tahun`}
        onChange={(e) => onChange(`${e.target.value}-${month}`)}
      >
        {years.map((y) => <option key={y} value={y}>{y}</option>)}
      </select>
    </span>
  )
}

function Pagination({ data, onPage }) {
  if (!data) return null
  // Halaman bisa kosong bila data terakhir di halaman itu dihapus;
  // tombol Sebelumnya tetap ditampilkan agar tidak terjebak.
  if (data.total_pages <= 1 && data.page <= 1) {
    return <div className="pagination"><span className="muted">Total {data.total} data</span></div>
  }
  return (
    <div className="pagination">
      <span className="muted">Total {data.total} data, halaman {data.page} dari {data.total_pages}</span>
      <div className="page-buttons">
        <button className="btn btn-ghost btn-small" disabled={data.page <= 1} onClick={() => onPage(data.page - 1)}>Sebelumnya</button>
        <button className="btn btn-ghost btn-small" disabled={data.page >= data.total_pages} onClick={() => onPage(data.page + 1)}>Berikutnya</button>
      </div>
    </div>
  )
}


// Nomor urut baris mengikuti pagination: halaman 2 mulai dari
// per_page + 1, dan seterusnya. Data API membawa page/per_page;
// daftar lokal (pengguna) memakai perPage yang diteruskan pemanggil.
function rowNumber(data, index, perPage = 10) {
  const page = data?.page || 1
  const size = data?.per_page || perPage
  return (page - 1) * size + index + 1
}

// Lencana nomor urut untuk daftar berbentuk kartu (bukan tabel).
function RowNo({ n }) {
  return <span className="row-no" aria-label={`Nomor ${n}`}>{n}</span>
}

// Tombol aksi ringkas (titik tiga) untuk satu baris/kartu data.
// Semua tindakan baris itu pindah ke popup menu ini; tidak ada
// fungsi yang hilang. Popup dirender lewat portal dengan posisi
// fixed yang dihitung dari tombolnya: rata kanan tombol, membuka
// ke atas bila ruang di bawah tidak cukup (baris terakhir), dan
// selalu dijepit di dalam layar agar tidak terpotong di tepi.
// Tutup dengan klik di luar, tombol Escape, atau memilih tindakan;
// fokus kembali ke tombol titik tiga setelah popup tertutup.
// Item: { label, onClick, danger, checked, hint, disabled,
//         dividerBefore, href, file: { accept, onFile } }
function ActionMenu({ label, header, items }) {
  const [open, setOpen] = useState(false)
  const [pos, setPos] = useState(null)
  const btnRef = useRef(null)
  const menuRef = useRef(null)
  const visibleItems = (items || []).filter(Boolean)

  const close = useCallback((restoreFocus = true) => {
    setOpen(false)
    setPos(null)
    if (restoreFocus) btnRef.current?.focus({ preventScroll: true })
  }, [])

  const place = useCallback(() => {
    const btn = btnRef.current
    const menu = menuRef.current
    if (!btn || !menu) return
    const rect = btn.getBoundingClientRect()
    const w = menu.offsetWidth
    const h = menu.offsetHeight
    const margin = 8
    const left = Math.max(margin, Math.min(rect.right - w, window.innerWidth - w - margin))
    let top = rect.bottom + 6
    if (top + h > window.innerHeight - margin) top = rect.top - h - 6
    top = Math.max(margin, Math.min(top, window.innerHeight - h - margin))
    setPos({ top, left })
  }, [])

  useLayoutEffect(() => {
    if (open) place()
  }, [open, place])

  // Fokus masuk ke pilihan pertama setelah posisi popup terpasang
  // (saat masih visibility:hidden peramban menolak fokus).
  const focusedRef = useRef(false)
  useEffect(() => {
    if (!open) { focusedRef.current = false; return }
    if (pos && !focusedRef.current) {
      focusedRef.current = true
      menuRef.current?.querySelector('[data-action-item]:not(:disabled)')?.focus({ preventScroll: true })
    }
  }, [open, pos])

  useEffect(() => {
    if (!open) return undefined
    function onPointerDown(e) {
      if (menuRef.current?.contains(e.target) || btnRef.current?.contains(e.target)) return
      close(false)
    }
    function onKey(e) {
      if (e.key === 'Escape') { e.stopPropagation(); close(true) }
    }
    document.addEventListener('mousedown', onPointerDown)
    document.addEventListener('touchstart', onPointerDown)
    document.addEventListener('keydown', onKey, true)
    window.addEventListener('resize', place)
    window.addEventListener('scroll', place, true)
    return () => {
      document.removeEventListener('mousedown', onPointerDown)
      document.removeEventListener('touchstart', onPointerDown)
      document.removeEventListener('keydown', onKey, true)
      window.removeEventListener('resize', place)
      window.removeEventListener('scroll', place, true)
    }
  }, [open, close, place])

  if (visibleItems.length === 0) {
    return <span className="muted action-none" aria-label="Tidak ada tindakan">—</span>
  }

  function onMenuKey(e) {
    const els = [...(menuRef.current?.querySelectorAll('[data-action-item]:not(:disabled)') || [])]
    if (!els.length) return
    const idx = els.indexOf(document.activeElement)
    if (e.key === 'ArrowDown') { e.preventDefault(); els[(idx + 1) % els.length].focus() }
    else if (e.key === 'ArrowUp') { e.preventDefault(); els[(idx - 1 + els.length) % els.length].focus() }
    else if (e.key === 'Home') { e.preventDefault(); els[0].focus() }
    else if (e.key === 'End') { e.preventDefault(); els[els.length - 1].focus() }
    else if (e.key === 'Tab') { e.preventDefault(); close(true) }
  }

  return (
    <>
      <button
        type="button"
        ref={btnRef}
        className="action-btn"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={label || 'Aksi'}
        title="Aksi"
        onClick={() => (open ? close(true) : setOpen(true))}
      >
        <span aria-hidden="true">⋯</span>
      </button>
      {open && createPortal(
        <div
          ref={menuRef}
          className="action-menu"
          role="menu"
          aria-label={label || 'Aksi'}
          style={pos
            ? { top: pos.top, left: pos.left, visibility: 'visible' }
            : { top: 0, left: 0, visibility: 'hidden' }}
          onKeyDown={onMenuKey}
        >
          {header && <div className="action-menu-head">{header}</div>}
          {visibleItems.map((item, i) => (
            <span key={i} className="action-menu-entry">
              {item.dividerBefore && i > 0 && <span className="action-menu-divider" aria-hidden="true" />}
              {item.href ? (
                <a
                  className={`action-menu-item${item.danger ? ' is-danger' : ''}`}
                  role="menuitem"
                  data-action-item
                  href={item.href}
                  target="_blank"
                  rel="noreferrer"
                  onClick={() => close(true)}
                >
                  <span>{item.label}</span>
                  {item.checked && <span className="action-menu-check" aria-hidden="true">✓</span>}
                </a>
              ) : item.file ? (
                <>
                  <button
                    type="button"
                    className={`action-menu-item${item.danger ? ' is-danger' : ''}`}
                    role="menuitem"
                    data-action-item
                    disabled={item.disabled}
                    onClick={(e) => e.currentTarget.parentElement.querySelector('input[type="file"]')?.click()}
                  >
                    <span>{item.label}</span>
                    {item.hint && <small className="muted">{item.hint}</small>}
                  </button>
                  <input
                    type="file"
                    accept={item.file.accept}
                    hidden
                    onChange={(e) => {
                      const file = e.target.files[0]
                      e.target.value = ''
                      if (file) { close(true); item.file.onFile(file) }
                    }}
                  />
                </>
              ) : (
                <button
                  type="button"
                  className={`action-menu-item${item.danger ? ' is-danger' : ''}`}
                  role="menuitem"
                  data-action-item
                  disabled={item.disabled}
                  onClick={() => { close(true); item.onClick?.() }}
                >
                  <span>{item.label}</span>
                  {item.checked
                    ? <span className="action-menu-check" aria-hidden="true">✓</span>
                    : item.hint && <small className="muted">{item.hint}</small>}
                </button>
              )}
            </span>
          ))}
        </div>,
        document.body
      )}
    </>
  )
}

// Modal dengan pengaman isian: bila formulir sudah disentuh/diisi,
// menutup lewat latar, tombol X, tombol Batal, atau Escape meminta
// konfirmasi dulu. Fokus masuk ke modal saat dibuka, terkurung di
// dalamnya selama terbuka, dan kembali ke pemicu saat ditutup.
function Modal({ title, onClose, children, dirty = false }) {
  const ref = useRef(null)
  const [touched, setTouched] = useState(false)
  const dirtyRef = useRef(false)
  dirtyRef.current = dirty || touched

  const attemptClose = useCallback(() => {
    if (dirtyRef.current && !confirm('Ada isian yang belum disimpan. Tutup formulir ini dan buang isian tersebut?')) {
      return
    }
    onClose()
  }, [onClose])

  useEffect(() => {
    const previous = document.activeElement
    const el = ref.current
    if (el) {
      const first = el.querySelector('input:not([type="hidden"]), select, textarea')
        || el.querySelector('button:not(.icon-btn)')
        || el.querySelector('button')
      if (first) first.focus()
    }
    return () => { if (previous && previous.focus) previous.focus() }
  }, [])

  useEffect(() => {
    function onKey(e) {
      if (e.key === 'Escape') {
        e.preventDefault()
        attemptClose()
      } else if (e.key === 'Tab' && ref.current) {
        const focusable = [...ref.current.querySelectorAll(
          'button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), a[href]'
        )].filter((n) => n.offsetParent !== null)
        if (focusable.length === 0) return
        const first = focusable[0]
        const last = focusable[focusable.length - 1]
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault(); last.focus()
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault(); first.focus()
        }
      }
    }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [attemptClose])

  function markTouched(e) {
    if (e.target.matches('input, select, textarea')) setTouched(true)
  }
  function onClickCapture(e) {
    const btn = e.target.closest('button')
    if (btn && btn.textContent.trim() === 'Batal') {
      e.preventDefault()
      e.stopPropagation()
      attemptClose()
    }
  }

  return (
    <div className="modal-backdrop" onClick={attemptClose}>
      <div
        className="modal"
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        onClick={(e) => e.stopPropagation()}
        onClickCapture={onClickCapture}
        onInputCapture={markTouched}
        onChangeCapture={markTouched}
      >
        <div className="modal-head">
          <h3>{title}</h3>
          <button className="icon-btn" onClick={attemptClose} aria-label="Tutup"><Icon name="close" size={18} /></button>
        </div>
        {children}
      </div>
    </div>
  )
}

function Field({ label, children }) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
    </label>
  )
}

export default function App() {
  const [user, setUser] = useState(null)
  const [recoveryCode, setRecoveryCode] = useState('')
  const [checking, setChecking] = useState(true)
  const [page, setPage] = useState('dashboard')
  const [toast, setToast] = useState('')
  const [welcomeOpen, setWelcomeOpen] = useState(false)
  const mobileNavRef = useRef(null)

  // Menu bawah bisa digulir mendatar; pastikan menu halaman aktif
  // selalu terlihat, termasuk bila pindah halaman lewat kartu
  // dashboard atau hasil pencarian (bukan lewat menu itu sendiri).
  useEffect(() => {
    mobileNavRef.current
      ?.querySelector('button.active')
      ?.scrollIntoView({ block: 'nearest', inline: 'center' })
  }, [page, user])
  const [theme, setTheme] = useState(initialTheme)

  useEffect(() => {
    document.documentElement.dataset.theme = theme
    try { localStorage.setItem(THEME_KEY, theme) } catch { /* abaikan */ }
  }, [theme])

  const toggleTheme = useCallback(
    () => setTheme((t) => (t === 'dark' ? 'light' : 'dark')),
    []
  )

  const toastTimer = useRef(null)
  const showToast = useCallback((msg) => {
    setToast(msg)
    // Timer toast sebelumnya dibatalkan agar tidak menghapus
    // toast yang lebih baru sebelum waktunya.
    if (toastTimer.current) clearTimeout(toastTimer.current)
    toastTimer.current = setTimeout(() => setToast(''), 3500)
  }, [])

  useEffect(() => {
    if (!getToken()) { setChecking(false); return }
    api('/me')
      .then((d) => setUser(d.user))
      .catch(() => { localStorage.removeItem('hunara_token'); setWelcomeMarker('') })
      .finally(() => setChecking(false))
  }, [])

  // Popup selamat datang hanya tampil setelah login dan setelah alur
  // kode pemulihan serta wajib ganti kata sandi awal selesai, yaitu
  // saat dashboard pertama kali terbuka. Penanda langsung diubah
  // menjadi "shown" saat popup tampil agar refresh di tengah popup,
  // pindah halaman, dan refresh sesi yang sama tidak memunculkannya
  // lagi. Sesi yang dipulihkan lewat /me tanpa login baru tidak
  // punya penanda "pending", jadi tidak ada popup.
  useEffect(() => {
    if (!user || recoveryCode || user.must_change_password) return
    if (welcomeMarker() === `pending:${user.id}`) {
      setWelcomeMarker(`shown:${user.id}`)
      setWelcomeOpen(true)
    }
  }, [user, recoveryCode])

  async function handleLogout() {
    try { await api('/logout', { method: 'POST' }) } catch { /* abaikan */ }
    localStorage.removeItem('hunara_token')
    setWelcomeMarker('')
    setWelcomeOpen(false)
    setUser(null)
    setPage('dashboard')
  }

  if (checking) {
    return (
      <div className="center-screen">
        <LoadingState label="Memuat Hunara Residence..." />
      </div>
    )
  }
  if (!user) {
    return (
      <LoginPage
        onLogin={(u, code) => {
          setWelcomeMarker(`pending:${u.id}`)
          setUser(u)
          if (code) setRecoveryCode(code)
        }}
      />
    )
  }
  if (recoveryCode) {
    return <RecoveryCodeScreen code={recoveryCode} onDone={() => setRecoveryCode('')} />
  }
  if (user.must_change_password) {
    return <ForceChangePassword user={user} onDone={setUser} onLogout={handleLogout} />
  }

  // Menu sidebar dikelompokkan; isinya menyesuaikan peran (warga
  // tidak melihat Keuangan, label rumah/iuran/laporan jadi miliknya).
  const menuGroups = [
    ['Utama', [
      ['dashboard', 'Dashboard', 'grid'],
      ['pengumuman', 'Pengumuman', 'megaphone'],
      ['akun', 'Akun Saya', 'user']
    ]],
    ['Keuangan', [
      ['iuran', user.role === 'warga' ? 'Iuran Saya' : 'Iuran', 'wallet'],
      ...(user.role !== 'warga' ? [['keuangan', 'Keuangan', 'chart']] : [])
    ]],
    ['Warga', [
      ['rumah', user.role === 'warga' ? 'Rumah Saya' : 'Data Rumah', 'home'],
      ['penghuni', user.role === 'warga' ? 'Penghuni Rumah' : 'Data Penghuni', 'users'],
      ['kendaraan', 'Kendaraan & Tamu', 'car']
    ]],
    ['Lingkungan', [
      ['laporan', user.role === 'warga' ? 'Laporan Saya' : 'Laporan Warga', 'clipboard'],
      ['jadwal', 'Jadwal', 'calendar'],
      ['fasilitas', 'Fasilitas', 'building']
    ]]
  ]
  const menus = menuGroups.flatMap(([, items]) => items)

  // Subjudul halaman dengan ketebalan reguler, menemani judul yang
  // juga tidak bold.
  const subtitles = {
    dashboard: `Selamat datang kembali, ${user.name}. Berikut ringkasan lingkungan Anda.`,
    rumah: user.role === 'warga' ? 'Detail rumah yang Anda tempati.' : 'Seluruh rumah di lingkungan, beserta penghuninya.',
    penghuni: user.role === 'warga' ? 'Penghuni yang tercatat di rumah Anda.' : 'Data penghuni setiap rumah.',
    iuran: user.role === 'warga' ? 'Tagihan dan pembayaran iuran rumah Anda.' : 'Tagihan iuran bulanan, pembayaran, dan tunggakan.',
    pengumuman: 'Informasi resmi dari pengelola untuk semua warga.',
    laporan: user.role === 'warga' ? 'Laporan dan keluhan yang Anda kirim.' : 'Laporan dan keluhan dari warga.',
    jadwal: 'Jadwal ronda dan kegiatan lingkungan.',
    kendaraan: 'Kendaraan penghuni dan catatan tamu masuk.',
    fasilitas: 'Pemesanan balai, lapangan, dan fasilitas bersama.',
    keuangan: 'Pemasukan iuran, pengeluaran, dan tunggakan per bulan.',
    akun: 'Profil, foto, dan keamanan akun Anda.'
  }

  return (
    <div className="layout">
      <aside className="sidebar">
        <div className="brand">
          <img className="brand-logo" src={logoUrl} alt="Logo Hunara Residence" />
          <div>
            <strong>Hunara Residence</strong>
            <small>Manajemen perumahan</small>
          </div>
        </div>
        <nav className="nav" aria-label="Menu utama">
          {menuGroups.map(([group, items]) => (
            <div className="nav-group" key={group}>
              <span className="nav-group-label">{group}</span>
              {items.map(([key, label, icon]) => (
                <button
                  key={key}
                  className={page === key ? 'nav-item active' : 'nav-item'}
                  aria-current={page === key ? 'page' : undefined}
                  onClick={() => setPage(key)}
                >
                  <Icon name={icon} size={18} />
                  <span>{label}</span>
                </button>
              ))}
            </div>
          ))}
        </nav>
      </aside>

      <main className="main">
        <header className="topbar">
          <div className="topbar-title">
            <h1>{menus.find(([k]) => k === page)?.[1]}</h1>
            {subtitles[page] && <p className="page-subtitle">{subtitles[page]}</p>}
          </div>
          <div className="top-actions">
            <TopTools go={setPage} />
            <ProfileMenu user={user} go={setPage} onLogout={handleLogout} />
          </div>
        </header>

        {page === 'dashboard' && <Dashboard user={user} go={setPage} />}
        {page === 'rumah' && <Houses user={user} toast={showToast} />}
        {page === 'penghuni' && <Residents user={user} toast={showToast} />}
        {page === 'iuran' && <Bills user={user} toast={showToast} />}
        {page === 'pengumuman' && <Announcements user={user} toast={showToast} />}
        {page === 'laporan' && <Reports user={user} toast={showToast} />}
        {page === 'jadwal' && <Schedules user={user} toast={showToast} />}
        {page === 'kendaraan' && <VehiclesGuests user={user} toast={showToast} />}
        {page === 'fasilitas' && <Facilities user={user} toast={showToast} />}
        {page === 'keuangan' && user.role !== 'warga' && <Finance user={user} toast={showToast} />}
        {page === 'akun' && <Account user={user} toast={showToast} onUserUpdate={setUser} theme={theme} onToggleTheme={toggleTheme} />}
      </main>

      <nav className="mobile-nav" aria-label="Menu utama" ref={mobileNavRef}>
        {menus.map(([key, label, icon]) => (
          <button key={key} className={page === key ? 'active' : ''} aria-current={page === key ? 'page' : undefined} onClick={() => setPage(key)}>
            <Icon name={icon} size={19} />
            <span>{label.replace('Data ', '').replace(' Saya', '').replace(' & Tamu', '').replace('Penghuni Rumah', 'Penghuni').replace('Laporan Warga', 'Laporan')}</span>
          </button>
        ))}
      </nav>

      {toast && <div className="toast">{toast}</div>}

      {welcomeOpen && (
        <WelcomePopup user={user} onClose={() => setWelcomeOpen(false)} />
      )}
    </div>
  )
}

// Popup sapaan sekali setelah login: foto/inisial, nama, dan peran.
// Memakai Modal yang sama dengan formulir lain, jadi tombol X, klik
// latar, Escape, dan jebakan fokus sudah tertangani.
function WelcomePopup({ user, onClose }) {
  return (
    <Modal title={`Selamat datang, ${user.name}`} onClose={onClose}>
      <div className="welcome-popup">
        <Avatar name={user.name} src={user.avatar_data} size="profile-avatar-lg" />
        <p className="muted welcome-detail">Anda masuk sebagai {ROLE_LABEL[user.role]}.</p>
        <button type="button" className="btn btn-primary btn-block" onClick={onClose}>
          Mulai
        </button>
      </div>
    </Modal>
  )
}

function LoginPage({ onLogin }) {
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [error, setError] = useState('')
  const [loading, setLoading] = useState(false)
  const [mode, setMode] = useState('login')
  const [reset, setReset] = useState({ username: '', code: '', new_password: '' })
  const [notice, setNotice] = useState('')


  async function forgot() {
    setError(''); setNotice('')
    try {
      const res = await fetch(API + '/auth/forgot', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: reset.username || username })
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(data.error || 'Gagal mengirim permintaan.')
      setNotice(data.message)
    } catch (err) { setError(err.message) }
  }

  async function submitReset(e) {
    e.preventDefault(); setError(''); setNotice('')
    try {
      const res = await fetch(API + '/auth/reset', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(reset)
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(data.error || 'Gagal mengganti kata sandi.')
      setNotice(data.message)
      setMode('login')
      setUsername(reset.username)
    } catch (err) { setError(err.message) }
  }

  async function submit(e) {
    e.preventDefault()
    setLoading(true)
    setError('')
    try {
      const res = await fetch(API + '/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username, password })
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(data.error || 'Gagal masuk.')
      localStorage.setItem('hunara_token', data.token)
      onLogin(data.user, data.recovery_code || '')
    } catch (err) {
      setError(err.message)
    } finally {
      setLoading(false)
    }
  }


  return (
    <div className="login-wrap">
      <div className="login-card">
        <div className="brand brand-center">
          <img className="brand-logo brand-logo-lg" src={logoUrl} alt="Logo Hunara Residence" />
          <div>
            <strong>Hunara Residence</strong>
            <small>Sistem manajemen perumahan</small>
          </div>
        </div>
        <p className="muted login-intro">Masuk untuk mengelola rumah, penghuni, iuran, pengumuman, laporan warga, dan jadwal lingkungan.</p>
        {mode === 'reset' ? (
          <form onSubmit={submitReset} className="form">
            <p className="muted">Hunara tidak mengirim email. Pengguna biasa minta kode reset 6 angka ke admin pengelola. Admin memakai kode pemulihan yang disimpan saat pertama masuk.</p>
            <Field label="Nama pengguna">
              <input value={reset.username} onChange={(e) => setReset({ ...reset, username: e.target.value })} required />
            </Field>
            <button type="button" className="btn btn-ghost" onClick={forgot}>Minta Kode ke Admin</button>
            <Field label="Kode reset dari admin / kode pemulihan admin">
              <input value={reset.code} onChange={(e) => setReset({ ...reset, code: e.target.value })} placeholder="6 angka, atau HNR-XXXX-XXXX-XXXX" required />
            </Field>
            <Field label="Kata sandi baru">
              <input type="password" minLength={8} value={reset.new_password} onChange={(e) => setReset({ ...reset, new_password: e.target.value })} required />
            </Field>
            {notice && <div className="notice">{notice}</div>}
            {error && <div className="alert">{error}</div>}
            <button className="btn btn-primary btn-block">Ganti Kata Sandi</button>
            <button type="button" className="btn btn-ghost btn-block" onClick={() => setMode('login')}>Kembali Masuk</button>
          </form>
        ) : (
        <form onSubmit={submit} className="form">
          <Field label="Nama pengguna">
            <input value={username} onChange={(e) => setUsername(e.target.value)} placeholder="Nama pengguna Anda" required autoFocus />
          </Field>
          <Field label="Kata sandi">
            <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} placeholder="Kata sandi Anda" required />
          </Field>
          {error && <div className="alert">{error}</div>}
          {notice && <div className="notice">{notice}</div>}
          <button className="btn btn-primary btn-block" disabled={loading}>{loading ? 'Memproses...' : 'Masuk'}</button>
          <button type="button" className="btn btn-ghost btn-block" onClick={() => { setMode('reset'); setReset({ ...reset, username }) }}>Lupa kata sandi?</button>
        </form>
        )}
      </div>
    </div>
  )
}

function RecoveryCodeScreen({ code, onDone }) {
  const [saved, setSaved] = useState(false)
  return (
    <div className="login-wrap">
      <div className="login-card">
        <div className="brand brand-center">
          <img className="brand-logo brand-logo-lg" src={logoUrl} alt="Logo Hunara Residence" />
          <div>
            <strong>Kode Pemulihan Admin</strong>
            <small>Simpan sebelum melanjutkan</small>
          </div>
        </div>
        <p>
          Ini satu-satunya jalan masuk kembali bila Anda lupa kata sandi admin,
          karena Hunara hanya punya satu admin dan tidak mengirim email.
          Kode ini hanya ditampilkan sekarang dan hanya bisa dipakai sekali.
        </p>
        <CodePanel
          title="Kode pemulihan Anda"
          code={code}
          note="Simpan di tempat aman, misalnya pengelola kata sandi atau catatan kertas di rumah. Bila kode ini hilang, buat kode baru dari menu Akun Saya selagi Anda masih bisa masuk."
        />
        <label className="check-row">
          <input type="checkbox" checked={saved} onChange={(e) => setSaved(e.target.checked)} />
          <span>Saya sudah menyimpan kode pemulihan ini.</span>
        </label>
        <button className="btn btn-primary btn-block" disabled={!saved} onClick={onDone}>
          Lanjut
        </button>
      </div>
    </div>
  )
}

function ForceChangePassword({ user, onDone, onLogout }) {
  const [pw, setPw] = useState({ current_password: '', new_password: '', confirm: '' })
  const [error, setError] = useState('')
  const [loading, setLoading] = useState(false)

  async function submit(e) {
    e.preventDefault()
    if (pw.new_password !== pw.confirm) { setError('Kata sandi baru dan ulangi kata sandi tidak sama.'); return }
    setLoading(true); setError('')
    try {
      const r = await api('/account/change-password', { method: 'POST', body: JSON.stringify(pw) })
      onDone(r.user || { ...user, must_change_password: false })
    } catch (err) {
      setError(err.message)
    } finally {
      setLoading(false)
    }
  }

  return (
    <div className="login-wrap">
      <div className="login-card">
        <div className="brand brand-center">
          <img className="brand-logo brand-logo-lg" src={logoUrl} alt="Logo Hunara Residence" />
          <div>
            <strong>Ganti Kata Sandi Awal</strong>
            <small>Halo, {user.name}</small>
          </div>
        </div>
        <p className="muted login-intro">
          Kata sandi awal yang ditentukan admin wajib diganti dengan kata sandi pilihan Anda sendiri sebelum memakai Hunara.
        </p>
        <form onSubmit={submit} className="form">
          <Field label="Kata sandi awal saat ini">
            <input type="password" value={pw.current_password} onChange={(e) => setPw({ ...pw, current_password: e.target.value })} required autoFocus />
          </Field>
          <Field label="Kata sandi baru (minimal 8 karakter)">
            <input type="password" minLength={8} value={pw.new_password} onChange={(e) => setPw({ ...pw, new_password: e.target.value })} required />
          </Field>
          <Field label="Ulangi kata sandi baru">
            <input type="password" minLength={8} value={pw.confirm} onChange={(e) => setPw({ ...pw, confirm: e.target.value })} required />
          </Field>
          {error && <div className="alert">{error}</div>}
          <button className="btn btn-primary btn-block" disabled={loading}>{loading ? 'Memproses...' : 'Ganti Kata Sandi'}</button>
          <button type="button" className="btn btn-ghost btn-block" onClick={onLogout}>Keluar</button>
        </form>
      </div>
    </div>
  )
}

function Dashboard({ user, go }) {
  const [data, setData] = useState(null)
  const [announcements, setAnnouncements] = useState(null)
  const [error, setError] = useState('')

  useEffect(() => {
    api('/dashboard').then(setData).catch((e) => setError(e.message))
    api('/announcements?per_page=3')
      .then((d) => setAnnouncements(d.items))
      .catch(() => setAnnouncements([]))
  }, [])

  if (error) return <div className="alert">{error}</div>
  if (!data) {
    return (
      <div aria-label="Memuat ringkasan">
        <div className="cards cards-3">
          {[0, 1, 2].map((i) => (
            <div key={i} className="card stat-card static skeleton-card">
              <span className="skeleton skeleton-line skeleton-w60" />
              <span className="skeleton skeleton-line skeleton-tall skeleton-w80" />
            </div>
          ))}
        </div>
        <div className="card"><LoadingState label="Memuat ringkasan..." /></div>
      </div>
    )
  }

  const warga = user.role === 'warga'
  const arrearsAmount = warga ? data.unpaid_amount : data.arrears_amount
  const arrearsCount = warga ? data.unpaid_bills : data.arrears_count
  const collectedPct = data.billed_this_month
    ? Math.min(100, Math.round((data.collected_this_month * 100) / data.billed_this_month))
    : 0

  // Kartu ringkasan: ikon berwarna, nilai menonjol, catatan konteks.
  const cards = warga
    ? [
        { label: 'Rumah Anda', value: data.house_label || '-', note: 'Rumah yang terhubung ke akun Anda', icon: 'home', tone: 'navy', target: 'rumah' },
        { label: 'Tagihan belum bayar', value: `${data.unpaid_bills} tagihan`, note: data.unpaid_bills ? 'Segera lunasi agar tidak menumpuk' : 'Semua tagihan sudah lunas', icon: 'wallet', tone: data.unpaid_bills ? 'warn' : 'lime', target: 'iuran' },
        { label: 'Total tunggakan Anda', value: rupiah(data.unpaid_amount), note: data.arrears_oldest_period ? `Tertua sejak ${periodLabel(data.arrears_oldest_period)}` : 'Tidak ada tunggakan', icon: 'alert', tone: data.unpaid_amount ? 'danger' : 'lime', target: 'iuran' },
        { label: 'Laporan Anda yang terbuka', value: data.open_reports, note: data.open_reports ? 'Sedang menunggu tindak lanjut' : 'Tidak ada laporan terbuka', icon: 'clipboard', tone: 'info', target: 'laporan' }
      ]
    : [
        { label: 'Total rumah', value: data.total_houses, note: `${data.occupied_houses} dihuni, ${data.empty_houses} kosong`, icon: 'home', tone: 'navy', target: 'rumah' },
        { label: 'Total penghuni', value: data.total_residents, note: 'Terdaftar di seluruh rumah', icon: 'users', tone: 'lime', target: 'penghuni' },
        { label: `Iuran terkumpul ${periodLabel(data.period)}`, value: rupiah(data.collected_this_month), note: `dari target ${rupiah(data.billed_this_month)} (${collectedPct}%)`, icon: 'wallet', tone: 'lime', target: 'iuran' },
        { label: 'Tunggakan', value: rupiah(data.arrears_amount), note: `${data.arrears_count} tagihan dari ${data.arrears_houses} rumah`, icon: 'alert', tone: data.arrears_amount ? 'danger' : 'lime', target: 'iuran' },
        { label: 'Rumah kosong', value: data.empty_houses, note: data.empty_houses ? 'Belum ada penghuni terdaftar' : 'Semua rumah dihuni', icon: 'building', tone: 'info', target: 'rumah' },
        { label: 'Laporan terbuka', value: data.open_reports, note: data.open_reports ? 'Menunggu tindak lanjut pengelola' : 'Tidak ada laporan terbuka', icon: 'clipboard', tone: 'warn', target: 'laporan' }
      ]

  return (
    <div>
      <div className={cards.length > 4 ? 'cards cards-3' : 'cards cards-4'}>
        {cards.map((c) => (
          <button key={c.label} className={`card stat-card tone-${c.tone}`} onClick={() => go(c.target)}>
            <span className="stat-top">
              <span className="stat-icon"><Icon name={c.icon} size={19} /></span>
              <span className="stat-label">{c.label}</span>
            </span>
            <strong className="stat-value">{c.value}</strong>
            <span className="stat-note">{c.note}</span>
          </button>
        ))}
      </div>

      <div className="dashboard-grid">
        <MonthlyChart monthly={data.monthly || []} warga={warga} />
        <ArrearsPanel
          monthly={data.monthly || []}
          amount={arrearsAmount}
          count={arrearsCount}
          houses={data.arrears_houses}
          oldest={data.arrears_oldest_period}
          warga={warga}
          go={go}
        />
      </div>

      <div className="card">
        <div className="card-head">
          <h3>Pengumuman terbaru</h3>
          <button className="btn btn-ghost btn-small" onClick={() => go('pengumuman')}>Lihat semua</button>
        </div>
        {announcements === null && <LoadingState label="Memuat pengumuman..." />}
        {announcements !== null && announcements.length === 0 && (
          <EmptyState icon="megaphone" title="Belum ada pengumuman" note="Pengumuman dari pengelola akan tampil di sini." />
        )}
        {(announcements || []).map((a, i) => (
          <div key={a.id} className="list-item announcement-item list-item-numbered">
            <RowNo n={i + 1} />
            <div className="list-item-main">
              <strong>{a.title}</strong>
              <p>{a.body}</p>
              <small className="muted">{dateLabel(a.created_at)}{a.author ? `, oleh ${a.author}` : ''}</small>
            </div>
          </div>
        ))}
      </div>
    </div>
  )
}

// Grafik iuran per bulan (6 bulan terakhir): batang target tagihan
// berbingkai navy, terisi hijau lime untuk yang terkumpul dan kuning
// untuk tunggakan/belum bayar, sehingga pemasukan vs target dan
// sisa tunggakan terbaca dalam satu batang.
function MonthlyChart({ monthly, warga }) {
  const max = Math.max(1, ...monthly.map((m) => m.billed || 0))
  const hasData = monthly.some((m) => (m.billed || 0) > 0)
  return (
    <section className="card chart-card" aria-label="Grafik iuran per bulan">
      <div className="card-head">
        <div>
          <h3>Iuran per bulan</h3>
          <p className="muted chart-sub">
            {warga ? 'Tagihan rumah Anda, 6 bulan terakhir.' : 'Pemasukan iuran lingkungan, 6 bulan terakhir.'}
          </p>
        </div>
        <span className="chart-legend" aria-hidden="true">
          <span><i className="legend-swatch swatch-collected" />Terkumpul</span>
          <span><i className="legend-swatch swatch-arrears" />Tunggakan</span>
          <span><i className="legend-swatch swatch-target" />Target</span>
        </span>
      </div>
      {!hasData ? (
        <EmptyState icon="chart" title="Belum ada tagihan iuran" note="Grafik akan muncul setelah tagihan bulanan dibuat." />
      ) : (
        <div className="chart" role="img" aria-label={monthly.map((m) => `${periodLabel(m.period)}: terkumpul ${rupiah(m.collected)} dari target ${rupiah(m.billed)}, tunggakan ${rupiah(m.arrears)}`).join('. ')}>
          {monthly.map((m) => {
            const targetH = Math.max(m.billed ? 4 : 0, Math.round(((m.billed || 0) * 100) / max))
            const collectedH = m.billed ? Math.round(((m.collected || 0) * 100) / m.billed) : 0
            const pct = m.billed ? Math.round(((m.collected || 0) * 100) / m.billed) : 0
            const [y, mo] = m.period.split('-')
            return (
              <div
                className="chart-col"
                key={m.period}
                title={`${periodLabel(m.period)}: terkumpul ${rupiah(m.collected)} dari target ${rupiah(m.billed)} (${pct}%), tunggakan ${rupiah(m.arrears)}`}
              >
                <span className="chart-value">{m.billed ? rupiahCompact(m.collected) : '-'}</span>
                <span className="chart-track">
                  <span className={m.billed ? 'chart-bar' : 'chart-bar chart-bar-empty'} style={{ height: `${targetH}%` }}>
                    <span className="chart-bar-arrears" style={{ height: `${100 - collectedH}%` }} />
                    <span className="chart-bar-collected" style={{ height: `${collectedH}%` }} />
                  </span>
                </span>
                <span className="chart-month">{MONTHS[Number(mo) - 1].slice(0, 3)} {y.slice(2)}</span>
                <span className={pct >= 100 ? 'chart-pct chart-pct-full' : 'chart-pct'}>{m.billed ? `${pct}%` : '—'}</span>
              </div>
            )
          })}
        </div>
      )}
    </section>
  )
}

// Panel tunggakan: total besar, jumlah tagihan/rumah, sejak kapan,
// dan rincian per bulan sebagai batang mendatar.
function ArrearsPanel({ monthly, amount, count, houses, oldest, warga, go }) {
  const rows = monthly.filter((m) => (m.arrears || 0) > 0)
  const max = Math.max(1, ...rows.map((m) => m.arrears || 0))
  return (
    <section className="card arrears-card" aria-label="Ringkasan tunggakan">
      <div className="card-head">
        <h3>{warga ? 'Tunggakan Anda' : 'Tunggakan iuran'}</h3>
        <span className={`stat-icon ${amount ? 'tone-danger-icon' : 'tone-lime-icon'}`}>
          <Icon name={amount ? 'alert' : 'check'} size={18} />
        </span>
      </div>
      {amount > 0 ? (
        <>
          <strong className="arrears-total">{rupiah(amount)}</strong>
          <p className="muted arrears-meta">
            {count} tagihan{warga ? '' : ` dari ${houses} rumah`}
            {oldest ? `, tertua sejak ${periodLabel(oldest)}` : ''}.
          </p>
          {rows.length > 0 && (
            <div className="arrears-rows">
              {rows.map((m) => (
                <div className="arrears-row" key={m.period}>
                  <span className="arrears-month">{periodLabel(m.period)}</span>
                  <span className="arrears-track">
                    <span className="arrears-fill" style={{ width: `${Math.max(6, Math.round(((m.arrears || 0) * 100) / max))}%` }} />
                  </span>
                  <span className="arrears-amount">{rupiahCompact(m.arrears)}</span>
                </div>
              ))}
            </div>
          )}
          <button className="btn btn-primary arrears-cta" onClick={() => go('iuran')}>
            {warga ? 'Lihat dan bayar iuran' : 'Lihat daftar tunggakan'}
          </button>
        </>
      ) : (
        <div className="arrears-clear">
          <EmptyState icon="check" title="Tidak ada tunggakan" note={warga ? 'Semua iuran rumah Anda sudah lunas. Terima kasih.' : 'Semua iuran warga sudah lunas.'} />
        </div>
      )}
    </section>
  )
}

function useList(path) {
  const [data, setData] = useState(null)
  const [error, setError] = useState('')
  const reload = useCallback(() => {
    api(path).then(setData).catch((e) => setError(e.message))
  }, [path])
  useEffect(reload, [reload])
  // loading hanya sebelum data pertama tiba; muat ulang setelah
  // simpan/hapus tidak mengosongkan tabel yang sedang terlihat.
  return { data, error, reload, setError, loading: data === null && !error }
}

function Toolbar({ search, setSearch, placeholder, children }) {
  return (
    <div className="toolbar">
      <input className="search" value={search} onChange={(e) => setSearch(e.target.value)} placeholder={placeholder} />
      {children}
    </div>
  )
}

function Houses({ user, toast }) {
  const [search, setSearch] = useState('')
  const [page, setPage] = useState(1)
  const [form, setForm] = useState(null)
  const path = `/houses?q=${encodeURIComponent(search)}&page=${page}&per_page=10`
  const { data, error, reload } = useList(path)
  const canEdit = user.role === 'admin'

  async function save(e) {
    e.preventDefault()
    try {
      if (form.id) {
        await api(`/houses/${form.id}`, { method: 'PUT', body: JSON.stringify(form) })
        toast('Data rumah diperbarui.')
      } else {
        await api('/houses', { method: 'POST', body: JSON.stringify(form) })
        toast('Rumah baru ditambahkan.')
      }
      setForm(null)
      reload()
    } catch (err) { toast(err.message) }
  }

  async function uploadPhoto(h, file) {
    if (!file) return
    try {
      const data = await readImageFile(file)
      await api(`/houses/${h.id}/photo`, { method: 'POST', body: JSON.stringify({ photo_data: data }) })
      toast('Foto rumah terpasang.')
      reload()
    } catch (err) { toast(err.message) }
  }

  async function remove(h) {
    if (!confirm(`Hapus rumah Blok ${h.block} No. ${h.number}?`)) return
    try {
      await api(`/houses/${h.id}`, { method: 'DELETE' })
      toast('Rumah dihapus.')
      reload()
    } catch (err) { toast(err.message) }
  }

  return (
    <div className="card">
      <Toolbar search={search} setSearch={(v) => { setSearch(v); setPage(1) }} placeholder="Cari blok, nomor, atau status rumah...">
        {canEdit && <button className="btn btn-primary" onClick={() => setForm({ block: '', number: '', status: 'kosong', notes: '' })}>Tambah Rumah</button>}
      </Toolbar>
      {error && <div className="alert">{error}</div>}
      <div className="table-wrap">
        <table className="table-houses">
          <thead><tr><th className="col-no">No</th><th>Rumah</th><th>Foto</th><th>Status</th><th>Penghuni</th><th>Catatan</th>{canEdit && <th className="col-action">Aksi</th>}</tr></thead>
          <tbody>
            {!data && !error && <LoadingRow colSpan={canEdit ? 7 : 6} label="Memuat data..." />}
            {(data?.items || []).map((h, i) => (
              <tr key={h.id}>
                <td className="col-no">{rowNumber(data, i)}</td>
                <td><strong>Blok {h.block} No. {h.number}</strong></td>
                <td>{h.photo_data ? <img className="house-photo" src={h.photo_data} alt={`Foto Blok ${h.block} No. ${h.number}`} /> : <span className="muted">Belum ada</span>}</td>
                <td><Badge value={h.status} /></td>
                <td>{h.resident_names || <span className="muted">Belum ada penghuni</span>}</td>
                <td>{h.notes || '-'}</td>
                {canEdit && (
                  <td className="actions">
                    <ActionMenu
                      label={`Aksi untuk rumah Blok ${h.block} No. ${h.number}`}
                      items={[
                        { label: 'Edit', onClick: () => setForm(h) },
                        { label: h.photo_data ? 'Ganti Foto' : 'Unggah Foto', file: { accept: 'image/png,image/jpeg,image/webp', onFile: (file) => uploadPhoto(h, file) } },
                        { label: 'Hapus', danger: true, dividerBefore: true, onClick: () => remove(h) }
                      ]}
                    />
                  </td>
                )}
              </tr>
            ))}
            {data && data.items.length === 0 && <EmptyRow colSpan={canEdit ? 7 : 6} title="Tidak ada data rumah" note="Coba ubah kata pencarian, atau tambah rumah baru." />}
          </tbody>
        </table>
      </div>
      <Pagination data={data} onPage={setPage} />
      {form && (
        <Modal title={form.id ? 'Edit Rumah' : 'Tambah Rumah'} onClose={() => setForm(null)}>
          <form className="form" onSubmit={save}>
            <div className="form-row">
              <Field label="Blok"><input value={form.block} maxLength={10} onChange={(e) => setForm({ ...form, block: e.target.value.toUpperCase() })} placeholder="Contoh: A" required /></Field>
              <Field label="Nomor"><input value={form.number} maxLength={10} onChange={(e) => setForm({ ...form, number: e.target.value })} placeholder="Contoh: 7" required /></Field>
            </div>
            <p className="muted small-note">Status dihuni/kosong mengikuti penghuni secara otomatis: rumah berstatus dihuni bila punya penghuni, kosong bila tidak.</p>
            <Field label="Catatan"><input value={form.notes || ''} maxLength={500} onChange={(e) => setForm({ ...form, notes: e.target.value })} placeholder="Opsional" /></Field>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">Simpan</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

function Residents({ user, toast }) {
  const [search, setSearch] = useState('')
  const [page, setPage] = useState(1)
  const [form, setForm] = useState(null)
  const [houses, setHouses] = useState([])
  const [importResult, setImportResult] = useState(null)
  const path = `/residents?q=${encodeURIComponent(search)}&page=${page}&per_page=10`
  const { data, error, reload } = useList(path)
  const canEdit = user.role === 'admin'

  useEffect(() => {
    if (canEdit) fetchHouseOptions().then(setHouses).catch(() => {})
  }, [canEdit])

  async function save(e) {
    e.preventDefault()
    const payload = { ...form, house_id: Number(form.house_id) }
    try {
      if (form.id) {
        await api(`/residents/${form.id}`, { method: 'PUT', body: JSON.stringify(payload) })
        toast('Data penghuni diperbarui.')
      } else {
        await api('/residents', { method: 'POST', body: JSON.stringify(payload) })
        toast('Penghuni baru ditambahkan.')
      }
      setForm(null)
      reload()
    } catch (err) { toast(err.message) }
  }

  async function importCsv(file) {
    if (!file) return
    try {
      const text = await file.text()
      const result = await api('/residents/import', { method: 'POST', body: JSON.stringify({ csv: text }) })
      setImportResult(result)
      reload()
    } catch (err) { toast(err.message) }
  }

  async function remove(r) {
    if (!confirm(`Hapus penghuni ${r.name}?`)) return
    try {
      await api(`/residents/${r.id}`, { method: 'DELETE' })
      toast('Penghuni dihapus.')
      reload()
    } catch (err) { toast(err.message) }
  }

  return (
    <div className="card">
      <Toolbar search={search} setSearch={(v) => { setSearch(v); setPage(1) }} placeholder="Cari nama, telepon, blok, atau nomor rumah...">
        {canEdit && (
          <>
            <label className="btn btn-ghost file-btn" title="Format CSV: nama,blok,nomor,telepon,status">Impor CSV
              <input type="file" accept=".csv,text/csv,text/plain" hidden onChange={(e) => importCsv(e.target.files[0])} />
            </label>
            <button className="btn btn-primary" onClick={() => setForm({ name: '', house_id: houses[0]?.id || '', phone: '', status: 'pemilik' })}>Tambah Penghuni</button>
          </>
        )}
      </Toolbar>
      {error && <div className="alert">{error}</div>}
      {importResult && (
        <div className="code-panel" role="alert">
          <strong>Hasil impor CSV: {importResult.message}</strong>
          {importResult.errors?.length > 0 && (
            <ul className="import-errors">
              {importResult.errors.map((e, i) => <li key={i}>{e}</li>)}
            </ul>
          )}
          <button type="button" className="btn btn-ghost btn-small" onClick={() => setImportResult(null)}>Tutup Laporan Impor</button>
        </div>
      )}
      <div className="table-wrap">
        <table className="table-residents">
          <thead><tr><th className="col-no">No</th><th>Nama</th><th>Rumah</th><th>Telepon</th><th>Status</th>{canEdit && <th className="col-action">Aksi</th>}</tr></thead>
          <tbody>
            {!data && !error && <LoadingRow colSpan={canEdit ? 6 : 5} label="Memuat data..." />}
            {(data?.items || []).map((r, i) => (
              <tr key={r.id}>
                <td className="col-no">{rowNumber(data, i)}</td>
                <td><strong>{r.name}</strong></td>
                <td>{r.house_label}</td>
                <td>{r.phone || '-'}</td>
                <td><Badge value={r.status} /></td>
                {canEdit && (
                  <td className="actions">
                    <ActionMenu
                      label={`Aksi untuk penghuni ${r.name}`}
                      items={[
                        { label: 'Edit', onClick: () => setForm(r) },
                        { label: 'Hapus', danger: true, dividerBefore: true, onClick: () => remove(r) }
                      ]}
                    />
                  </td>
                )}
              </tr>
            ))}
            {data && data.items.length === 0 && <EmptyRow colSpan={canEdit ? 6 : 5} title="Tidak ada data penghuni" note="Coba ubah kata pencarian, atau tambah penghuni baru." />}
          </tbody>
        </table>
      </div>
      <Pagination data={data} onPage={setPage} />
      {form && (
        <Modal title={form.id ? 'Edit Penghuni' : 'Tambah Penghuni'} onClose={() => setForm(null)}>
          <form className="form" onSubmit={save}>
            <Field label="Nama lengkap"><input value={form.name} maxLength={100} onChange={(e) => setForm({ ...form, name: e.target.value })} required /></Field>
            <Field label="Rumah">
              <select value={form.house_id} onChange={(e) => setForm({ ...form, house_id: e.target.value })} required>
                <option value="">Pilih rumah</option>
                {houses.map((h) => <option key={h.id} value={h.id}>Blok {h.block} No. {h.number}</option>)}
              </select>
            </Field>
            <div className="form-row">
              <Field label="Telepon"><input value={form.phone || ''} maxLength={20} onChange={(e) => setForm({ ...form, phone: e.target.value })} placeholder="08..." /></Field>
              <Field label="Status">
                <select value={form.status} onChange={(e) => setForm({ ...form, status: e.target.value })}>
                  <option value="pemilik">Pemilik</option>
                  <option value="penyewa">Penyewa</option>
                </select>
              </Field>
            </div>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">Simpan</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

function Bills({ user, toast }) {
  const [search, setSearch] = useState('')
  const [page, setPage] = useState(1)
  const [period, setPeriod] = useState(currentPeriod())
  const [status, setStatus] = useState('')
  const [generateForm, setGenerateForm] = useState(null)
  const [payForm, setPayForm] = useState(null)
  const [block, setBlock] = useState('')
  const [proofForm, setProofForm] = useState(null)
  const [qrBill, setQrBill] = useState(null)
  const [payments, setPayments] = useState([])
  const [paymentsData, setPaymentsData] = useState(null)
  const [payPage, setPayPage] = useState(1)
  const path = `/bills?q=${encodeURIComponent(search)}&period=${period}&status=${status}&block=${encodeURIComponent(block)}&page=${page}&per_page=10`
  const { data, error, reload } = useList(path)
  const canManage = user.role === 'admin' || user.role === 'bendahara'
  const summary = data?.summary
  // Kolom Aksi hanya tampil bila ada tindakan: pengelola selalu
  // punya tindakan, warga hanya pada tagihan yang belum bayar.
  const showBillAction = canManage || (data?.items || []).some((b) => b.status === 'belum')

  const loadPayments = useCallback(() => {
    api(`/payments?page=${payPage}&per_page=10`)
      .then((d) => {
        setPayments(d.items)
        setPaymentsData(d)
        if (d.items.length === 0 && payPage > 1) setPayPage(payPage - 1)
      })
      .catch(() => {})
  }, [payPage])
  useEffect(loadPayments, [loadPayments])

  async function submitProof(e) {
    e.preventDefault()
    try {
      const result = await api(`/bills/${proofForm.id}/proof`, {
        method: 'POST',
        body: JSON.stringify({ method: proofForm.method, proof_data: proofForm.proof_data, note: proofForm.note })
      })
      toast(result.message)
      setProofForm(null); reload(); loadPayments()
    } catch (err) { toast(err.message) }
  }

  async function verify(pay, accept) {
    try {
      await api(`/payments/${pay.id}/verify`, { method: 'POST', body: JSON.stringify({ accept }) })
      toast(accept ? `Pembayaran ${pay.house_label} diterima dan lunas.` : `Bukti ${pay.house_label} ditolak.`)
      reload(); loadPayments()
    } catch (err) { toast(err.message) }
  }

  function waLink(b) {
    const phone = waNumber(b.resident_phone)
    const text = encodeURIComponent(`Halo ${b.resident_name || 'Bapak/Ibu'}, pengingat iuran Hunara Residence ${b.house_label} periode ${periodLabel(b.period)} sebesar ${rupiah(b.amount)} belum tercatat lunas. Mohon dibayar sebelum ${dateLabel(b.due_date)}. Terima kasih.`)
    return `https://wa.me/${phone}?text=${text}`
  }

  async function generate(e) {
    e.preventDefault()
    try {
      const result = await api('/bills/generate', {
        method: 'POST',
        body: JSON.stringify({ period: generateForm.period, amount: Number(generateForm.amount), due_date: generateForm.due_date })
      })
      toast(result.message)
      setPeriod(generateForm.period)
      setGenerateForm(null)
      reload()
    } catch (err) { toast(err.message) }
  }

  async function pay(e) {
    e.preventDefault()
    try {
      await api(`/bills/${payForm.id}/pay`, { method: 'POST', body: JSON.stringify({ method: payForm.method }) })
      toast(`Pembayaran ${payForm.house_label} tercatat lunas.`)
      setPayForm(null)
      reload()
    } catch (err) { toast(err.message) }
  }

  async function unpay(b) {
    if (!confirm(`Batalkan status lunas untuk ${b.house_label} periode ${periodLabel(b.period)}?`)) return
    try {
      await api(`/bills/${b.id}/unpay`, { method: 'POST' })
      toast('Status tagihan dikembalikan menjadi belum bayar.')
      reload()
    } catch (err) { toast(err.message) }
  }

  async function remove(b) {
    if (!confirm(`Hapus tagihan ${b.house_label} periode ${periodLabel(b.period)}?`)) return
    try {
      await api(`/bills/${b.id}`, { method: 'DELETE' })
      toast('Tagihan dihapus.')
      reload()
    } catch (err) { toast(err.message) }
  }

  return (
    <div>
      {summary && (
        <div className="cards cards-4">
          <div className="card stat-card static tone-navy"><span className="stat-top"><span className="stat-icon"><Icon name="wallet" size={19} /></span><span className="stat-label">{user.role === 'warga' ? 'Total iuran rumah Anda pada filter ini' : 'Total tagihan tampil'}</span></span><strong className="stat-value">{rupiah(summary.billed)}</strong></div>
          <div className="card stat-card static tone-lime"><span className="stat-top"><span className="stat-icon"><Icon name="check" size={19} /></span><span className="stat-label">{user.role === 'warga' ? 'Iuran Anda yang sudah lunas' : 'Pemasukan terkumpul'}</span></span><strong className="stat-value">{rupiah(summary.collected)}</strong></div>
          <div className="card stat-card static tone-warn"><span className="stat-top"><span className="stat-icon"><Icon name="clipboard" size={19} /></span><span className="stat-label">{user.role === 'warga' ? 'Tagihan Anda belum bayar' : 'Tagihan belum bayar'}</span></span><strong className="stat-value">{summary.unpaid_count} tagihan</strong></div>
          <div className="card stat-card static tone-danger"><span className="stat-top"><span className="stat-icon"><Icon name="alert" size={19} /></span><span className="stat-label">{user.role === 'warga' ? 'Total tunggakan Anda' : 'Total tunggakan tampil'}</span></span><strong className="stat-value">{rupiah(summary.unpaid_amount)}</strong></div>
        </div>
      )}
      <div className="card">
        <div className="toolbar toolbar-bills">
          <input className="search" value={search} onChange={(e) => { setSearch(e.target.value); setPage(1) }} placeholder={user.role === 'warga' ? 'Cari tagihan rumah Anda...' : 'Cari rumah...'} aria-label="Cari tagihan" />
          {period
            ? <MonthPicker label="Periode iuran" value={period} onChange={(v) => { setPeriod(v); setPage(1) }} />
            : <span className="field-inline-label">Semua periode iuran</span>}
          <button className="btn btn-ghost btn-small" onClick={() => { setPeriod(period ? '' : currentPeriod()); setPage(1) }}>
            {period ? 'Semua periode' : 'Periode bulan ini'}
          </button>
          <span className="field-inline">
            <span className="field-inline-label">Status iuran</span>
            <select value={status} onChange={(e) => { setStatus(e.target.value); setPage(1) }} aria-label="Status iuran">
              <option value="">Semua status</option>
              <option value="lunas">Lunas</option>
              <option value="belum">Belum bayar</option>
              <option value="menunggu">Menunggu verifikasi</option>
            </select>
          </span>
          {user.role !== 'warga' && (
            <span className="field-inline">
              <span className="field-inline-label">Blok</span>
              <select value={block} onChange={(e) => { setBlock(e.target.value); setPage(1) }} aria-label="Filter blok">
                <option value="">Semua blok</option>
                {(data?.blocks || []).map((b) => <option key={b} value={b}>Blok {b}</option>)}
              </select>
            </span>
          )}
          {canManage && (
            <button className="btn btn-primary" onClick={() => setGenerateForm({ period: currentPeriod(), amount: 150000, due_date: '' })}>
              Buat Tagihan Bulanan
            </button>
          )}
        </div>
        <p className="muted small-note">
          {period ? `Menampilkan iuran periode ${periodLabel(period)}.` : 'Menampilkan iuran semua periode, termasuk tunggakan bulan sebelumnya.'}
          {user.role === 'warga' && ' Anda hanya melihat tagihan rumah Anda sendiri. Unggah bukti pembayaran, lalu bendahara memverifikasinya sebelum status menjadi lunas.'}
          {user.role === 'bendahara' && ' Bukti pembayaran diunggah warga pemilik rumah; Anda memverifikasinya atau mencatat pembayaran manual lewat Catat Bayar.'}
        </p>
        {error && <div className="alert">{error}</div>}
        <div className="table-wrap">
          <table className="table-bills">
            <thead><tr><th className="col-no">No</th><th>Rumah</th><th>Periode iuran</th><th className="col-amount">Nominal iuran</th><th>Jatuh tempo</th><th>Status iuran</th><th>Pembayaran</th>{showBillAction && <th className="col-action">Aksi</th>}</tr></thead>
            <tbody>
              {!data && !error && <LoadingRow colSpan={showBillAction ? 8 : 7} label="Memuat data..." />}
              {(data?.items || []).map((b, i) => (
                <tr key={b.id}>
                  <td className="col-no">{rowNumber(data, i)}</td>
                  <td className="col-house"><strong>{b.house_label}</strong></td>
                  <td className="col-period">{periodLabel(b.period)}</td>
                  <td className="col-amount">{rupiah(b.amount)}</td>
                  <td className="col-due">{dateLabel(b.due_date)}</td>
                  <td className="col-status"><Badge value={b.status} /></td>
                  {/* Kolom Pembayaran cukup metode bayarnya saja,
                      tanpa tanggal pembayaran. */}
                  <td className="col-payment">{b.status === 'lunas' ? (b.payment_method || 'Tunai') : '-'}</td>
                  {showBillAction && (
                  <td className="actions">
                    <ActionMenu
                      label={`Aksi untuk tagihan ${b.house_label} periode ${periodLabel(b.period)}`}
                      items={[
                        user.role === 'warga' && b.status === 'belum' && { label: 'Unggah Bukti', onClick: () => setProofForm({ ...b, method: 'Transfer', proof_data: '', note: '' }) },
                        user.role === 'warga' && b.status === 'belum' && { label: 'Cara Bayar QRIS', onClick: () => setQrBill(b) },
                        canManage && b.status !== 'lunas' && { label: 'Catat Bayar', onClick: () => setPayForm({ ...b, method: 'Tunai' }) },
                        canManage && b.status === 'lunas' && { label: 'Batalkan Lunas', onClick: () => unpay(b) },
                        canManage && b.status !== 'lunas' && b.resident_phone && { label: 'Ingatkan via WhatsApp', href: waLink(b) },
                        canManage && { label: 'Hapus', danger: true, dividerBefore: true, onClick: () => remove(b) }
                      ]}
                    />
                  </td>
                  )}
                </tr>
              ))}
              {data && data.items.length === 0 && <EmptyRow colSpan={showBillAction ? 8 : 7} title="Tidak ada tagihan pada filter ini" note="Coba ganti periode, status, atau kata pencarian." />}
            </tbody>
          </table>
        </div>
        <Pagination data={data} onPage={setPage} />
      </div>

      <div className="card">
        <h3>{canManage ? 'Verifikasi dan riwayat pembayaran' : 'Riwayat pembayaran saya'}</h3>
        {payments.length === 0 && <EmptyState icon="wallet" title="Belum ada bukti pembayaran" note="Bukti pembayaran yang diunggah warga akan tampil di sini." />}
        {payments.map((pay, i) => (
          <div key={pay.id} className="list-item list-item-row">
            <RowNo n={rowNumber(paymentsData, i)} />
            <div className="payment-row">
              {pay.proof_data && <img className="proof-thumb" src={pay.proof_data} alt="Bukti transfer" />}
              <div>
                <strong>{pay.house_label}, {periodLabel(pay.period)}</strong>
                <p>{rupiah(pay.amount)} lewat {pay.method}{pay.submitted_by ? `, oleh ${pay.submitted_by}` : ''}</p>
                <small className="muted">{dateLabel(pay.created_at)}{pay.note ? `, ${pay.note}` : ''}</small>
              </div>
            </div>
            <div className="actions">
              <Badge value={pay.status} />
              {canManage && pay.status === 'menunggu' && pay.submitted_by_id !== user.id && (
                <ActionMenu
                  label={`Aksi verifikasi pembayaran ${pay.house_label} periode ${periodLabel(pay.period)}`}
                  items={[
                    { label: 'Terima', onClick: () => verify(pay, true) },
                    { label: 'Tolak', danger: true, onClick: () => verify(pay, false) }
                  ]}
                />
              )}
            </div>
          </div>
        ))}
        <Pagination data={paymentsData} onPage={setPayPage} />
      </div>

      {proofForm && (
        <Modal title="Unggah Bukti Pembayaran" onClose={() => setProofForm(null)}>
          <form className="form" onSubmit={submitProof}>
            <p>{proofForm.house_label}, periode {periodLabel(proofForm.period)}, sebesar <strong>{rupiah(proofForm.amount)}</strong>. Setelah diunggah, bendahara memverifikasi sebelum status menjadi lunas.</p>
            <Field label="Cara pembayaran">
              <select value={proofForm.method} onChange={(e) => setProofForm({ ...proofForm, method: e.target.value })}>
                <option>Transfer</option>
                <option>QRIS</option>
                <option>Tunai</option>
                <option>Lainnya</option>
              </select>
            </Field>
            <Field label="Foto atau tangkapan layar bukti">
              <input type="file" accept="image/png,image/jpeg,image/webp" required
                onChange={async (e) => {
                  const file = e.target.files[0]
                  if (!file) return
                  try {
                    setProofForm({ ...proofForm, proof_data: await readImageFile(file) })
                  } catch (err) { toast(err.message) }
                }} />
            </Field>
            {proofForm.proof_data && <img className="proof-preview" src={proofForm.proof_data} alt="Pratinjau bukti pembayaran" />}
            <Field label="Catatan">
              <input value={proofForm.note} maxLength={500} onChange={(e) => setProofForm({ ...proofForm, note: e.target.value })} placeholder="Contoh: transfer dari rekening Budi" />
            </Field>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setProofForm(null)}>Batal</button>
              <button className="btn btn-primary" disabled={!proofForm.proof_data}>Kirim Bukti</button>
            </div>
          </form>
        </Modal>
      )}

      {qrBill && (
        <Modal title="Cara Bayar QRIS Manual" onClose={() => setQrBill(null)}>
          <div className="qr-box">
            <QrContoh />
            <p><strong>Gambar QR ini contoh, bukan QRIS asli.</strong></p>
            <p className="muted">Hunara belum terhubung ke payment gateway. Pengelola perlu memasang QRIS resmi mereka, lalu warga membayar {rupiah(qrBill.amount)} untuk {qrBill.house_label} periode {periodLabel(qrBill.period)} dan mengunggah buktinya di sini untuk diverifikasi bendahara.</p>
            <button className="btn btn-primary" onClick={() => { setProofForm({ ...qrBill, method: 'QRIS', proof_data: '', note: '' }); setQrBill(null) }}>Sudah Bayar, Unggah Bukti</button>
          </div>
        </Modal>
      )}

      {generateForm && (
        <Modal title="Buat Tagihan Bulanan" onClose={() => setGenerateForm(null)}>
          <form className="form" onSubmit={generate}>
            <p className="muted">Tagihan dibuat untuk semua rumah berstatus dihuni. Rumah yang sudah punya tagihan pada periode yang sama akan dilewati.</p>
            <Field label="Periode iuran">
              <MonthPicker label="" value={generateForm.period} onChange={(v) => setGenerateForm({ ...generateForm, period: v })} />
            </Field>
            <Field label="Nominal per rumah (Rp, maksimal 1 miliar)"><input type="number" min="1" max="1000000000" value={generateForm.amount} onChange={(e) => setGenerateForm({ ...generateForm, amount: e.target.value })} required /></Field>
            <Field label="Tanggal jatuh tempo"><input type="date" value={generateForm.due_date} onChange={(e) => setGenerateForm({ ...generateForm, due_date: e.target.value })} /></Field>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setGenerateForm(null)}>Batal</button>
              <button className="btn btn-primary">Buat Tagihan</button>
            </div>
          </form>
        </Modal>
      )}

      {payForm && (
        <Modal title="Catat Pembayaran" onClose={() => setPayForm(null)}>
          <form className="form" onSubmit={pay}>
            <p>{payForm.house_label}, periode {periodLabel(payForm.period)}, sebesar <strong>{rupiah(payForm.amount)}</strong>.</p>
            <Field label="Cara pembayaran">
              <select value={payForm.method} onChange={(e) => setPayForm({ ...payForm, method: e.target.value })}>
                <option>Tunai</option>
                <option>Transfer</option>
                <option>QRIS</option>
                <option>Lainnya</option>
              </select>
            </Field>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setPayForm(null)}>Batal</button>
              <button className="btn btn-primary">Tandai Lunas</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

function Announcements({ user, toast }) {
  const [page, setPage] = useState(1)
  const [form, setForm] = useState(null)
  const { data, error, reload } = useList(`/announcements?page=${page}&per_page=10`)
  const canCreate = user.role === 'admin' || user.role === 'bendahara'
  const canDelete = user.role === 'admin'

  async function save(e) {
    e.preventDefault()
    try {
      await api('/announcements', { method: 'POST', body: JSON.stringify(form) })
      toast('Pengumuman diterbitkan.')
      setForm(null)
      setPage(1)
      reload()
    } catch (err) { toast(err.message) }
  }

  async function remove(a) {
    if (!confirm(`Hapus pengumuman "${a.title}"?`)) return
    try {
      await api(`/announcements/${a.id}`, { method: 'DELETE' })
      toast('Pengumuman dihapus.')
      reload()
    } catch (err) { toast(err.message) }
  }

  return (
    <div className="card">
      <div className="toolbar">
        <p className="muted toolbar-note">Informasi resmi dari pengelola untuk semua warga.</p>
        {canCreate && <button className="btn btn-primary" onClick={() => setForm({ title: '', body: '' })}>Buat Pengumuman</button>}
      </div>
      {error && <div className="alert">{error}</div>}
      {(data?.items || []).map((a, i) => (
        <div key={a.id} className="list-item list-item-row list-item-numbered">
          <RowNo n={rowNumber(data, i)} />
          <div className="list-item-main">
            <strong>{a.title}</strong>
            <p>{a.body}</p>
            <small className="muted">{dateLabel(a.created_at)}{a.author ? `, oleh ${a.author}` : ''}</small>
          </div>
          {canDelete && (
            <ActionMenu
              label={`Aksi untuk pengumuman ${a.title}`}
              items={[{ label: 'Hapus', danger: true, onClick: () => remove(a) }]}
            />
          )}
        </div>
      ))}
      {!data && !error && <LoadingState label="Memuat pengumuman..." />}
      {data && data.items.length === 0 && <EmptyState icon="megaphone" title="Belum ada pengumuman" note="Pengumuman dari pengelola akan tampil di sini." />}
      <Pagination data={data} onPage={setPage} />
      {form && (
        <Modal title="Buat Pengumuman" onClose={() => setForm(null)}>
          <form className="form" onSubmit={save}>
            <Field label="Judul"><input value={form.title} maxLength={150} onChange={(e) => setForm({ ...form, title: e.target.value })} required /></Field>
            <Field label="Isi pengumuman"><textarea rows={5} maxLength={5000} value={form.body} onChange={(e) => setForm({ ...form, body: e.target.value })} required /></Field>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">Terbitkan</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

const MAX_ATTACHMENT_BYTES = 5 * 1024 * 1024
const ATTACHMENT_TYPES = {
  'image/jpeg': 'jpg',
  'image/png': 'png',
  'image/webp': 'webp',
  'application/pdf': 'pdf'
}

function formatFileSize(bytes) {
  const n = Number(bytes || 0)
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1).replace('.', ',')} KB`
  return `${(n / (1024 * 1024)).toFixed(1).replace('.', ',')} MB`
}

// Lampiran diambil dengan token login (bukan tautan publik), lalu
// ditampilkan lewat object URL sementara di peramban.
async function fetchAttachmentUrl(reportId) {
  const res = await fetch(`${API}/reports/${reportId}/attachment`, {
    headers: { Authorization: `Bearer ${getToken()}` }
  })
  if (!res.ok) {
    const data = await res.json().catch(() => ({}))
    throw new Error(data.error || 'Lampiran tidak dapat dibuka. Coba lagi.')
  }
  return URL.createObjectURL(await res.blob())
}

// Nama file untuk ditampilkan: ekstensi ganda hasil unggahan
// (contoh "Pass Foto 3x4.jpg.jpg") dirapikan menjadi satu ekstensi.
// Nama asli tetap dipakai untuk unduhan dan judul tooltip.
function attachmentDisplayName(name) {
  let display = String(name || 'Lampiran')
  while (/(\.[a-z0-9]{2,5})\1$/i.test(display)) {
    display = display.replace(/(\.[a-z0-9]{2,5})\1$/i, '$1')
  }
  return display
}

function ReportAttachment({ report, toast }) {
  const attachment = report.attachment
  const displayName = attachmentDisplayName(attachment.name)
  const isImage = attachment.mime?.startsWith('image/')
  const [thumbUrl, setThumbUrl] = useState('')
  const [viewerUrl, setViewerUrl] = useState('')
  const [loading, setLoading] = useState(false)

  useEffect(() => {
    if (!isImage) return undefined
    setThumbUrl('')
    let url = ''
    let cancelled = false
    fetchAttachmentUrl(report.id)
      .then((u) => {
        if (cancelled) { URL.revokeObjectURL(u); return }
        url = u
        setThumbUrl(u)
      })
      .catch(() => {})
    return () => { cancelled = true; if (url) URL.revokeObjectURL(url) }
  }, [report.id, isImage, attachment.name, attachment.size])

  useEffect(() => () => { if (viewerUrl && viewerUrl !== thumbUrl) URL.revokeObjectURL(viewerUrl) }, [viewerUrl, thumbUrl])

  async function openViewer() {
    if (thumbUrl) { setViewerUrl(thumbUrl); return }
    setLoading(true)
    try {
      setViewerUrl(await fetchAttachmentUrl(report.id))
    } catch (err) { toast(err.message) } finally { setLoading(false) }
  }

  // Lampiran tampil ringkas satu baris (pratinjau kecil, nama file,
  // keterangan) agar tidak mendominasi baris laporan. Seluruh chip
  // adalah satu tombol besar untuk membuka lampiran.
  return (
    <>
      <button
        type="button"
        className="attachment-chip"
        onClick={openViewer}
        disabled={loading}
        aria-label={isImage ? `Lihat foto bukti ${displayName} lebih besar` : `Buka PDF bukti ${displayName}`}
      >
        {isImage && thumbUrl ? (
          <img className="attachment-thumb attachment-thumb-sm" src={thumbUrl} alt="" />
        ) : (
          <span className="attachment-thumb-placeholder" aria-hidden="true">
            <Icon name={isImage ? 'image' : 'file'} size={20} />
          </span>
        )}
        <span className="attachment-chip-meta">
          <strong className="attachment-chip-name" title={attachment.name}>{displayName}</strong>
          <small className="muted attachment-chip-note">Lampiran bukti · {isImage ? 'Foto' : 'PDF'} · {formatFileSize(attachment.size)}</small>
        </span>
        <span className="attachment-open" aria-hidden="true">
          {loading ? 'Membuka...' : isImage ? 'Lihat' : 'Buka'}
        </span>
      </button>
      {viewerUrl && (
        <Modal title={displayName} onClose={() => setViewerUrl('')}>
          {isImage
            ? <img className="attachment-viewer-img" src={viewerUrl} alt={`Foto bukti: ${displayName}`} />
            : <iframe className="attachment-pdf-frame" src={viewerUrl} title={`PDF bukti: ${displayName}`} />}
          <div className="form-actions">
            {!isImage && (
              <a className="btn btn-ghost" href={viewerUrl} target="_blank" rel="noreferrer">Buka di Tab Baru</a>
            )}
            <a className="btn btn-primary" href={viewerUrl} download={attachment.name}>Unduh</a>
          </div>
        </Modal>
      )}
    </>
  )
}

function Reports({ user, toast }) {
  const [search, setSearch] = useState('')
  const [status, setStatus] = useState('')
  const [page, setPage] = useState(1)
  const [form, setForm] = useState(null)
  const path = `/reports?q=${encodeURIComponent(search)}&status=${status}&page=${page}&per_page=10`
  const { data, error, reload } = useList(path)

  function openCreate() {
    setForm({ title: '', body: '', category: 'Umum', attachment_data: '', attachment_name: '', attachment_size: 0, existing_attachment: null, remove_attachment: false })
  }

  function openEdit(r) {
    setForm({
      id: r.id, title: r.title, body: r.body, category: r.category,
      attachment_data: '', attachment_name: '', attachment_size: 0,
      existing_attachment: r.attachment || null, remove_attachment: false
    })
  }

  async function pickAttachment(file) {
    if (!file) return
    if (file.size > MAX_ATTACHMENT_BYTES) {
      toast('Lampiran terlalu besar. Maksimal 5 MB.')
      return
    }
    // Sebagian peramban tidak mengisi tipe WebP; tebak dari ekstensi.
    // Isi file tetap divalidasi server dengan magic bytes.
    const ext = (file.name.split('.').pop() || '').toLowerCase()
    const mime = ATTACHMENT_TYPES[file.type] ? file.type
      : ext === 'jpg' || ext === 'jpeg' ? 'image/jpeg'
        : ext === 'png' ? 'image/png'
          : ext === 'webp' ? 'image/webp'
            : ext === 'pdf' ? 'application/pdf' : ''
    if (!mime) {
      toast('Lampiran harus berupa foto JPG, PNG, WebP, atau file PDF yang valid.')
      return
    }
    try {
      const dataUrl = await fileToDataUrl(file)
      setForm((f) => ({
        ...f,
        attachment_data: dataUrl.replace(/^data:[^;]*;base64,/, `data:${mime};base64,`),
        attachment_name: file.name,
        attachment_size: file.size,
        remove_attachment: false
      }))
    } catch { toast('File tidak dapat dibaca. Coba pilih file lain.') }
  }

  async function save(e) {
    e.preventDefault()
    const payload = { title: form.title, body: form.body, category: form.category }
    if (form.attachment_data) {
      payload.attachment_data = form.attachment_data
      payload.attachment_name = form.attachment_name
    } else if (form.id && form.remove_attachment) {
      payload.attachment_data = ''
      payload.attachment_name = ''
    }
    try {
      if (form.id) {
        await api(`/reports/${form.id}`, { method: 'PUT', body: JSON.stringify(payload) })
        toast('Laporan diperbarui.')
      } else {
        await api('/reports', { method: 'POST', body: JSON.stringify(payload) })
        toast('Laporan terkirim. Terima kasih.')
        setPage(1)
      }
      setForm(null)
      reload()
    } catch (err) { toast(err.message) }
  }

  async function changeStatus(r, next) {
    try {
      await api(`/reports/${r.id}/status`, { method: 'PATCH', body: JSON.stringify({ status: next }) })
      toast('Status laporan diperbarui.')
      reload()
    } catch (err) { toast(err.message) }
  }

  async function remove(r) {
    if (!confirm(`Hapus laporan "${r.title}"?${r.attachment ? ' Lampiran buktinya ikut terhapus.' : ''}`)) return
    try {
      await api(`/reports/${r.id}`, { method: 'DELETE' })
      toast('Laporan dihapus.')
      reload()
    } catch (err) { toast(err.message) }
  }

  const newAttachmentIsImage = form?.attachment_data?.startsWith('data:image/')
  const items = data?.items || []
  // Aturan aksi laporan (ditegakkan juga di server): admin dapat
  // mengubah status, mengedit, dan menghapus semua laporan; pemilik
  // laporan (termasuk warga) dapat mengedit dan menghapus laporannya
  // sendiri. Bendahara yang melihat laporan iuran warga lain tidak
  // punya aksi pada laporan itu. Kolom Aksi hanya tampil bila ada
  // baris pada halaman ini yang memang bisa ditindaklanjuti; bila
  // tidak ada sama sekali, kolomnya hilang total (tanpa strip).
  const canActOn = (r) => user.role === 'admin' || r.is_mine
  const showActionColumn = items.some(canActOn)

  return (
    <div className="card">
      <div className="toolbar">
        <input className="search" value={search} onChange={(e) => { setSearch(e.target.value); setPage(1) }} placeholder="Cari laporan..." />
        <select value={status} onChange={(e) => { setStatus(e.target.value); setPage(1) }} aria-label="Status laporan">
          <option value="">Semua status</option>
          <option value="baru">Baru</option>
          <option value="diproses">Diproses</option>
          <option value="selesai">Selesai</option>
        </select>
        <button className="btn btn-primary" onClick={openCreate}>Buat Laporan</button>
      </div>
      {user.role === 'warga' && <p className="muted small-note">Anda hanya melihat laporan yang Anda buat sendiri.</p>}
      {user.role === 'bendahara' && <p className="muted small-note">Anda melihat laporan Anda sendiri dan laporan warga kategori Iuran. Lampiran bukti hanya dapat dibuka oleh pemilik laporan dan admin.</p>}
      {error && <div className="alert">{error}</div>}
      {items.length > 0 && (
        <div className="table-wrap table-wrap-reports">
          <table className={`table-reports${showActionColumn ? ' has-action' : ''}`}>
            <thead>
              <tr>
                <th className="col-no">No</th>
                <th>Laporan</th>
                <th className="col-report-status">Status</th>
                {showActionColumn && <th className="col-action">Aksi</th>}
              </tr>
            </thead>
            <tbody>
              {items.map((r, i) => (
                <tr key={r.id}>
                  <td className="col-no">{rowNumber(data, i)}</td>
                  <td className="report-main">
                    <strong className="report-title">{r.title}</strong>
                    <p className="report-body">{r.body}</p>
                    <small className="muted report-meta">
                      {r.category}, {dateLabel(r.created_at)}
                      {r.reporter ? `, oleh ${r.reporter}` : ''}
                      {r.house_label ? <> (<span className="nowrap">{r.house_label}</span>)</> : ''}
                    </small>
                    {r.attachment && <ReportAttachment report={r} toast={toast} />}
                  </td>
                  <td className="report-status"><Badge value={r.status} /></td>
                  {showActionColumn && (
                    <td className="actions">
                      {canActOn(r) && (
                        <ActionMenu
                          label={`Aksi untuk laporan ${r.title}`}
                          items={[
                            ...(user.role === 'admin' ? [
                              { label: 'Status: Baru', checked: r.status === 'baru', disabled: r.status === 'baru', onClick: () => changeStatus(r, 'baru') },
                              { label: 'Status: Diproses', checked: r.status === 'diproses', disabled: r.status === 'diproses', onClick: () => changeStatus(r, 'diproses') },
                              { label: 'Status: Selesai', checked: r.status === 'selesai', disabled: r.status === 'selesai', onClick: () => changeStatus(r, 'selesai') }
                            ] : []),
                            { label: 'Edit', dividerBefore: user.role === 'admin', onClick: () => openEdit(r) },
                            { label: 'Hapus', danger: true, onClick: () => remove(r) }
                          ]}
                        />
                      )}
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {!data && !error && <LoadingState label="Memuat laporan..." />}
      {data && data.items.length === 0 && <EmptyState icon="clipboard" title="Tidak ada laporan pada filter ini" note="Coba ganti filter status atau kata pencarian." />}
      <Pagination data={data} onPage={setPage} />
      {form && (
        <Modal title={form.id ? 'Edit Laporan' : 'Buat Laporan'} dirty={Boolean(form.attachment_data || form.remove_attachment)} onClose={() => setForm(null)}>
          <form className="form" onSubmit={save}>
            <Field label="Judul laporan"><input value={form.title} maxLength={150} onChange={(e) => setForm({ ...form, title: e.target.value })} placeholder="Contoh: Lampu jalan mati" required /></Field>
            <Field label="Kategori">
              <select value={form.category} onChange={(e) => setForm({ ...form, category: e.target.value })}>
                <option>Umum</option>
                <option>Fasilitas</option>
                <option>Kebersihan</option>
                <option>Keamanan</option>
                <option>Iuran</option>
              </select>
            </Field>
            <Field label="Isi laporan"><textarea rows={5} maxLength={5000} value={form.body} onChange={(e) => setForm({ ...form, body: e.target.value })} placeholder="Ceritakan masalahnya dengan jelas." required /></Field>
            <Field label="Foto/file bukti (opsional)">
              <input
                type="file"
                accept=".jpg,.jpeg,.png,.webp,.pdf,image/jpeg,image/png,image/webp,application/pdf"
                onChange={(e) => { pickAttachment(e.target.files[0]); e.target.value = '' }}
              />
              <small className="muted">JPG, PNG, WebP, atau PDF, maksimal 5 MB. Boleh dikosongkan. Lampiran hanya dapat dibuka Anda dan admin.</small>
            </Field>
            {form.attachment_data ? (
              <div className="attachment-box">
                {newAttachmentIsImage && <img className="attachment-thumb" src={form.attachment_data} alt="Pratinjau lampiran bukti" />}
                <div className="attachment-meta">
                  <strong className="attachment-name" title={form.attachment_name}>{attachmentDisplayName(form.attachment_name)}</strong>
                  <small className="muted">{formatFileSize(form.attachment_size)}{form.id && form.existing_attachment ? ', menggantikan lampiran lama' : ''}</small>
                  <div className="actions">
                    <button type="button" className="btn btn-ghost btn-small" onClick={() => setForm({ ...form, attachment_data: '', attachment_name: '', attachment_size: 0 })}>Batalkan Pilihan</button>
                  </div>
                </div>
              </div>
            ) : form.existing_attachment && (
              <div className="attachment-box">
                <div className="attachment-meta">
                  <span className="attachment-label">Lampiran saat ini</span>
                  <strong className="attachment-name" title={form.existing_attachment.name}>{attachmentDisplayName(form.existing_attachment.name)}</strong>
                  <small className="muted">
                    {form.remove_attachment
                      ? 'Lampiran akan dihapus saat laporan disimpan.'
                      : `${formatFileSize(form.existing_attachment.size)}. Pilih file baru di atas untuk menggantinya.`}
                  </small>
                  <div className="actions">
                    <button type="button" className="btn btn-ghost btn-small" onClick={() => setForm({ ...form, remove_attachment: !form.remove_attachment })}>
                      {form.remove_attachment ? 'Pertahankan Lampiran' : 'Hapus Lampiran'}
                    </button>
                  </div>
                </div>
              </div>
            )}
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">{form.id ? 'Simpan Laporan' : 'Kirim Laporan'}</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

function Schedules({ user, toast }) {
  const [kind, setKind] = useState('')
  const [page, setPage] = useState(1)
  const [form, setForm] = useState(null)
  const { data, error, reload } = useList(`/schedules?kind=${kind}&page=${page}&per_page=10`)
  const canEdit = user.role === 'admin'

  async function save(e) {
    e.preventDefault()
    try {
      if (form.id) {
        await api(`/schedules/${form.id}`, { method: 'PUT', body: JSON.stringify(form) })
        toast('Jadwal diperbarui.')
      } else {
        await api('/schedules', { method: 'POST', body: JSON.stringify(form) })
        toast('Jadwal baru ditambahkan.')
      }
      setForm(null)
      reload()
    } catch (err) { toast(err.message) }
  }

  async function remove(s) {
    if (!confirm(`Hapus jadwal "${s.title}"?`)) return
    try {
      await api(`/schedules/${s.id}`, { method: 'DELETE' })
      toast('Jadwal dihapus.')
      reload()
    } catch (err) { toast(err.message) }
  }

  return (
    <div className="card">
      <div className="toolbar">
        <select value={kind} onChange={(e) => { setKind(e.target.value); setPage(1) }} aria-label="Jenis jadwal">
          <option value="">Semua jadwal</option>
          <option value="ronda">Ronda</option>
          <option value="kegiatan">Kegiatan</option>
        </select>
        {canEdit && (
          <button className="btn btn-primary" onClick={() => setForm({ title: '', kind: 'ronda', date: localDateStr(), time: '22:00', location: '', pic: '', notes: '' })}>
            Tambah Jadwal
          </button>
        )}
      </div>
      {error && <div className="alert">{error}</div>}
      <div className="table-wrap">
        <table className="table-schedules">
          <thead><tr><th className="col-no">No</th><th>Jadwal</th><th>Jenis</th><th>Tanggal</th><th>Waktu</th><th>Lokasi</th><th>Penanggung jawab</th>{canEdit && <th className="col-action">Aksi</th>}</tr></thead>
          <tbody>
            {!data && !error && <LoadingRow colSpan={canEdit ? 8 : 7} label="Memuat data..." />}
            {(data?.items || []).map((s, i) => (
              <tr key={s.id}>
                <td className="col-no">{rowNumber(data, i)}</td>
                <td><strong>{s.title}</strong>{s.notes ? <div className="muted">{s.notes}</div> : null}</td>
                <td><Badge value={s.kind} /></td>
                <td>{dateLabel(s.date)}</td>
                <td>{s.time || '-'}</td>
                <td>{s.location || '-'}</td>
                <td>{s.pic || '-'}</td>
                {canEdit && (
                  <td className="actions">
                    <ActionMenu
                      label={`Aksi untuk jadwal ${s.title}`}
                      items={[
                        { label: 'Edit', onClick: () => setForm(s) },
                        { label: 'Hapus', danger: true, dividerBefore: true, onClick: () => remove(s) }
                      ]}
                    />
                  </td>
                )}
              </tr>
            ))}
            {data && data.items.length === 0 && <EmptyRow colSpan={canEdit ? 8 : 7} title="Tidak ada jadwal" note="Jadwal ronda dan kegiatan akan tampil di sini." />}
          </tbody>
        </table>
      </div>
      <Pagination data={data} onPage={setPage} />
      {form && (
        <Modal title={form.id ? 'Edit Jadwal' : 'Tambah Jadwal'} onClose={() => setForm(null)}>
          <form className="form" onSubmit={save}>
            <Field label="Judul"><input value={form.title} maxLength={150} onChange={(e) => setForm({ ...form, title: e.target.value })} required /></Field>
            <div className="form-row">
              <Field label="Jenis">
                <select value={form.kind} onChange={(e) => setForm({ ...form, kind: e.target.value })}>
                  <option value="ronda">Ronda</option>
                  <option value="kegiatan">Kegiatan</option>
                </select>
              </Field>
              <Field label="Tanggal"><input type="date" value={form.date} onChange={(e) => setForm({ ...form, date: e.target.value })} required /></Field>
            </div>
            <div className="form-row">
              <Field label="Waktu"><input type="time" value={(form.time || '').replace('.', ':')} onChange={(e) => setForm({ ...form, time: e.target.value })} /></Field>
              <Field label="Lokasi"><input value={form.location || ''} onChange={(e) => setForm({ ...form, location: e.target.value })} /></Field>
            </div>
            <Field label="Penanggung jawab atau peserta"><input value={form.pic || ''} onChange={(e) => setForm({ ...form, pic: e.target.value })} /></Field>
            <Field label="Catatan"><input value={form.notes || ''} onChange={(e) => setForm({ ...form, notes: e.target.value })} placeholder="Opsional" /></Field>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">Simpan</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

function fileToDataUrl(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result)
    reader.onerror = reject
    reader.readAsDataURL(file)
  })
}

function QrContoh() {
  const cells = []
  let seed = 42
  for (let i = 0; i < 21 * 21; i++) {
    seed = (seed * 1103515245 + 12345) % 2147483648
    cells.push(seed % 3 !== 0)
  }
  const finder = (x, y) => (x < 7 && y < 7) || (x > 13 && y < 7) || (x < 7 && y > 13)
  return (
    <div className="qr-contoh" aria-label="Gambar QR contoh, bukan QRIS asli">
      {cells.map((on, i) => {
        const x = i % 21
        const y = Math.floor(i / 21)
        const edge = finder(x, y) && (x === 0 || x === 6 || x === 14 || x === 20 || y === 0 || y === 6 || y === 14 || y === 20)
        const core = finder(x, y) && x % 14 >= 2 && x % 14 <= 4 && y % 14 >= 2 && y % 14 <= 4
        return <span key={i} className={edge || core || (!finder(x, y) && on) ? 'on' : ''} />
      })}
      <strong>CONTOH</strong>
    </div>
  )
}

function ProfileMenu({ user, go, onLogout }) {
  const [open, setOpen] = useState(false)
  const wrapRef = useRef(null)
  // Pill profile cukup nama saja, tanpa peran. Di dropdown, peran
  // hanya ditampilkan bila berbeda dari nama agar tidak dobel.
  const roleLabel = ROLE_LABEL[user.role]
  const showRoleInDropdown = user.name.trim().toLowerCase() !== roleLabel.toLowerCase()
  const dropdownDetail = [showRoleInDropdown ? roleLabel : null, user.house_label || null]
    .filter(Boolean)
    .join(', ')

  useEffect(() => {
    if (!open) return undefined
    function onDocClick(e) {
      if (wrapRef.current && !wrapRef.current.contains(e.target)) setOpen(false)
    }
    function onKey(e) {
      if (e.key === 'Escape') setOpen(false)
    }
    document.addEventListener('mousedown', onDocClick)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('mousedown', onDocClick)
      document.removeEventListener('keydown', onKey)
    }
  }, [open])

  return (
    <div className="profile-menu" ref={wrapRef}>
      <button
        type="button"
        className="profile-btn"
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Menu akun ${user.name}`}
      >
        <Avatar name={user.name} src={user.avatar_data} />
        <span className="profile-btn-text">
          <strong>{user.name}</strong>
        </span>
      </button>
      {open && (
        <div className="profile-dropdown" role="menu">
          <div className="profile-dropdown-head">
            <Avatar name={user.name} src={user.avatar_data} size="profile-avatar-lg" />
            <div className="profile-dropdown-meta">
              <strong>{user.name}</strong>
              {dropdownDetail && <small>{dropdownDetail}</small>}
            </div>
          </div>
          <button
            type="button"
            className="profile-dropdown-item"
            role="menuitem"
            onClick={() => { setOpen(false); go('akun') }}
          >
            Akun Saya
          </button>
          <button
            type="button"
            className="profile-dropdown-item profile-dropdown-logout"
            role="menuitem"
            onClick={() => { setOpen(false); onLogout() }}
          >
            <Icon name="logout" size={16} />Keluar
          </button>
        </div>
      )}
    </div>
  )
}

function TopTools({ go }) {
  const [q, setQ] = useState('')
  const [results, setResults] = useState(null)
  const [notifs, setNotifs] = useState(null)
  const [open, setOpen] = useState(false)
  const wrapRef = useRef(null)

  useEffect(() => {
    if (!open && !results) return undefined
    function onDocClick(e) {
      if (wrapRef.current && !wrapRef.current.contains(e.target)) {
        setOpen(false)
        setResults(null)
      }
    }
    function onKey(e) {
      if (e.key === 'Escape') { setOpen(false); setResults(null) }
    }
    document.addEventListener('mousedown', onDocClick)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('mousedown', onDocClick)
      document.removeEventListener('keydown', onKey)
    }
  }, [open, results])

  const loadNotifs = useCallback(() => {
    api('/notifications').then(setNotifs).catch(() => {})
  }, [])
  useEffect(loadNotifs, [loadNotifs])

  useEffect(() => {
    if (q.trim().length < 2) { setResults(null); return }
    const t = setTimeout(() => {
      setOpen(false)
      api(`/search?q=${encodeURIComponent(q)}`).then((d) => setResults(d.items)).catch(() => setResults([]))
    }, 300)
    return () => clearTimeout(t)
  }, [q])

  // Membuka/menutup lonceng tidak menandai apa pun sebagai terbaca.
  // Notifikasi ditandai terbaca per item, atau semua lewat tombolnya.
  function toggleBell() {
    const next = !open
    setOpen(next)
    if (next) { setResults(null); loadNotifs() }
  }
  async function markOne(n) {
    if (n.is_read) return
    await api(`/notifications/${n.id}/read`, { method: 'POST' }).catch(() => {})
    loadNotifs()
  }
  async function markAll() {
    await api('/notifications/read', { method: 'POST' }).catch(() => {})
    loadNotifs()
  }

  return (
    <div className="top-tools" ref={wrapRef}>
      <div className="global-search">
        <span className="search-icon"><Icon name="search" size={17} /></span>
        <input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Cari di Hunara..." aria-label="Pencarian menyeluruh" />
        {results && (
          <div className="search-results">
            {results.length === 0 && <EmptyState icon="search" title="Tidak ada hasil" note={`Tidak ada hasil untuk "${q}".`} />}
            {results.map((r, i) => (
              <button key={i} onClick={() => { go(r.page); setQ(''); setResults(null) }}>
                <small>{r.kind}</small>
                <strong>{r.title}</strong>
                <span className="muted">{r.subtitle}</span>
              </button>
            ))}
          </div>
        )}
      </div>
      <div className="bell-wrap">
        <button className="btn btn-ghost bell-btn" onClick={toggleBell} aria-label="Notifikasi" aria-expanded={open}>
          <Icon name="bell" size={22} />{notifs?.unread > 0 && <span className="bell-count">{notifs.unread}</span>}
        </button>
        {open && (
          <div className="notif-panel">
            <div className="notif-panel-head">
              <strong className="notif-panel-title">Notifikasi</strong>
              {notifs?.unread > 0 && (
                <button type="button" className="btn btn-ghost btn-small" onClick={markAll}>Tandai semua dibaca</button>
              )}
            </div>
            {notifs === null && <LoadingState label="Memuat notifikasi..." />}
            {notifs !== null && (notifs.items || []).length === 0 && <EmptyState icon="bell" title="Belum ada notifikasi" note="Tagihan baru dan pengumuman akan muncul di sini." />}
            {(notifs?.items || []).map((n) => (
              <div key={n.id} className={n.is_read ? 'notif-item' : 'notif-item unread'}>
                <strong>{n.title}</strong>
                <p>{n.body}</p>
                <small className="muted">{dateLabel(n.created_at)}</small>
                {!n.is_read && (
                  <div className="actions">
                    <button type="button" className="btn btn-ghost btn-small" onClick={() => markOne(n)}>Tandai dibaca</button>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  )
}

function VehiclesGuests({ user, toast }) {
  const [tab, setTab] = useState('kendaraan')
  const [search, setSearch] = useState('')
  const [page, setPage] = useState(1)
  const [form, setForm] = useState(null)
  const [houses, setHouses] = useState([])
  const path = tab === 'kendaraan'
    ? `/vehicles?q=${encodeURIComponent(search)}&page=${page}&per_page=10`
    : `/guests?q=${encodeURIComponent(search)}&page=${page}&per_page=10`
  const { data, error, reload } = useList(path)
  const canGuest = user.role !== 'warga'
  const canManageVehicles = user.role === 'admin' || user.role === 'warga'
  // Kolom Aksi tamu hanya tampil bila ada tamu yang belum keluar
  // dan peran penampil boleh mencatatnya.
  const showGuestAction = canGuest && (data?.items || []).some((g) => !g.check_out)

  useEffect(() => {
    fetchHouseOptions().then(setHouses).catch(() => {})
  }, [])

  async function saveVehicle(e) {
    e.preventDefault()
    try {
      await api('/vehicles', { method: 'POST', body: JSON.stringify({ house_id: Number(form.house_id), plate: form.plate, kind: form.vehicle_kind, brand: form.brand, owner_name: form.owner_name, notes: form.notes }) })
      toast('Kendaraan terdaftar.')
      setForm(null); reload()
    } catch (err) { toast(err.message) }
  }
  async function saveGuest(e) {
    e.preventDefault()
    try {
      await api('/guests', { method: 'POST', body: JSON.stringify({ ...form, house_id: Number(form.house_id) }) })
      toast('Tamu tercatat masuk.')
      setForm(null); reload()
    } catch (err) { toast(err.message) }
  }
  async function removeVehicle(v) {
    if (!confirm(`Hapus kendaraan ${v.plate}?`)) return
    try { await api(`/vehicles/${v.id}`, { method: 'DELETE' }); toast('Kendaraan dihapus.'); reload() } catch (err) { toast(err.message) }
  }
  async function checkout(g) {
    try { await api(`/guests/${g.id}/checkout`, { method: 'POST' }); toast(`${g.name} tercatat keluar.`); reload() } catch (err) { toast(err.message) }
  }

  return (
    <div className="card">
      <div className="tabs">
        <button className={tab === 'kendaraan' ? 'tab active' : 'tab'} onClick={() => { setTab('kendaraan'); setPage(1) }}>Kendaraan Penghuni</button>
        <button className={tab === 'tamu' ? 'tab active' : 'tab'} onClick={() => { setTab('tamu'); setPage(1) }}>Catatan Tamu</button>
      </div>
      <Toolbar search={search} setSearch={(v) => { setSearch(v); setPage(1) }} placeholder={tab === 'kendaraan' ? 'Cari nomor polisi atau pemilik...' : 'Cari nama tamu atau nomor polisi...'}>
        {tab === 'kendaraan'
          ? canManageVehicles && <button className="btn btn-primary" onClick={() => setForm({ kind: 'vehicle', house_id: user.house_id || houses[0]?.id || '', plate: '', vehicle_kind: 'Mobil', brand: '', owner_name: user.role === 'warga' ? user.name : '', notes: '' })}>Daftar Kendaraan</button>
          : canGuest && <button className="btn btn-primary" onClick={() => setForm({ kind: 'guest', name: '', house_id: houses[0]?.id || '', purpose: '', plate: '' })}>Catat Tamu Masuk</button>}
      </Toolbar>
      {error && <div className="alert">{error}</div>}
      {user.role === 'bendahara' && tab === 'kendaraan' && (
        <p className="muted small-note">Bendahara hanya melihat daftar kendaraan; pendaftaran dan penghapusan kendaraan dilakukan admin atau warga pemilik rumah.</p>
      )}
      <div className="table-wrap">
        {tab === 'kendaraan' ? (
          <table className="table-vehicles">
            <thead><tr><th className="col-no">No</th><th>Nomor polisi</th><th>Jenis</th><th>Merek</th><th>Pemilik</th><th>Rumah</th>{canManageVehicles && <th className="col-action">Aksi</th>}</tr></thead>
            <tbody>
              {!data && !error && <LoadingRow colSpan={canManageVehicles ? 7 : 6} label="Memuat data..." />}
              {(data?.items || []).map((v, i) => (
                <tr key={v.id}>
                  <td className="col-no">{rowNumber(data, i)}</td>
                  <td><strong>{v.plate}</strong></td><td>{v.kind}</td><td>{v.brand || '-'}</td>
                  <td>{v.owner_name || '-'}</td><td>{v.house_label}</td>
                  {canManageVehicles && (
                    <td className="actions">
                      <ActionMenu
                        label={`Aksi untuk kendaraan ${v.plate}`}
                        items={[{ label: 'Hapus', danger: true, onClick: () => removeVehicle(v) }]}
                      />
                    </td>
                  )}
                </tr>
              ))}
              {data && data.items.length === 0 && <EmptyRow colSpan={canManageVehicles ? 7 : 6} title="Belum ada kendaraan terdaftar" note="Kendaraan penghuni yang dicatat akan tampil di sini." />}
            </tbody>
          </table>
        ) : (
          <table className="table-guests">
            <thead><tr><th className="col-no">No</th><th>Tamu</th><th>Tujuan rumah</th><th>Keperluan</th><th>Kendaraan</th><th>Masuk</th><th>Keluar</th>{showGuestAction && <th className="col-action">Aksi</th>}</tr></thead>
            <tbody>
              {!data && !error && <LoadingRow colSpan={showGuestAction ? 8 : 7} label="Memuat data..." />}
              {(data?.items || []).map((g, i) => (
                <tr key={g.id}>
                  <td className="col-no">{rowNumber(data, i)}</td>
                  <td><strong>{g.name}</strong></td><td>{g.house_label}</td><td>{g.purpose || '-'}</td>
                  <td>{g.plate || '-'}</td><td>{dateLabel(g.check_in)}</td>
                  <td>{g.check_out ? dateLabel(g.check_out) : <Badge value="menunggu" />}</td>
                  {showGuestAction && (
                    <td className="actions">
                      {!g.check_out && (
                        <ActionMenu
                          label={`Aksi untuk tamu ${g.name}`}
                          items={[{ label: 'Catat Keluar', onClick: () => checkout(g) }]}
                        />
                      )}
                    </td>
                  )}
                </tr>
              ))}
              {data && data.items.length === 0 && <EmptyRow colSpan={showGuestAction ? 8 : 7} title="Belum ada catatan tamu" note="Tamu yang dicatat masuk akan tampil di sini." />}
            </tbody>
          </table>
        )}
      </div>
      <Pagination data={data} onPage={setPage} />
      {form?.kind === 'vehicle' && (
        <Modal title="Daftar Kendaraan" onClose={() => setForm(null)}>
          <form className="form" onSubmit={saveVehicle}>
            <Field label="Rumah">
              <select value={form.house_id} disabled={user.role === 'warga'} onChange={(e) => setForm({ ...form, house_id: e.target.value })} required>
                {houses.map((h) => <option key={h.id} value={h.id}>Blok {h.block} No. {h.number}</option>)}
              </select>
            </Field>
            <div className="form-row">
              <Field label="Nomor polisi"><input value={form.plate} maxLength={20} onChange={(e) => setForm({ ...form, plate: e.target.value })} placeholder="B 1234 ABC" required /></Field>
              <Field label="Jenis">
                <select value={form.vehicle_kind} onChange={(e) => setForm({ ...form, vehicle_kind: e.target.value })}>
                  <option>Mobil</option><option>Motor</option><option>Lainnya</option>
                </select>
              </Field>
            </div>
            <div className="form-row">
              <Field label="Merek"><input value={form.brand} onChange={(e) => setForm({ ...form, brand: e.target.value })} /></Field>
              <Field label="Nama pemilik"><input value={form.owner_name} onChange={(e) => setForm({ ...form, owner_name: e.target.value })} /></Field>
            </div>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">Simpan</button>
            </div>
          </form>
        </Modal>
      )}
      {form?.kind === 'guest' && (
        <Modal title="Catat Tamu Masuk" onClose={() => setForm(null)}>
          <form className="form" onSubmit={saveGuest}>
            <Field label="Nama tamu"><input value={form.name} maxLength={100} onChange={(e) => setForm({ ...form, name: e.target.value })} required /></Field>
            <Field label="Rumah tujuan">
              <select value={form.house_id} onChange={(e) => setForm({ ...form, house_id: e.target.value })} required>
                {houses.map((h) => <option key={h.id} value={h.id}>Blok {h.block} No. {h.number}</option>)}
              </select>
            </Field>
            <div className="form-row">
              <Field label="Keperluan"><input value={form.purpose} onChange={(e) => setForm({ ...form, purpose: e.target.value })} placeholder="Bertamu, antar paket..." /></Field>
              <Field label="Nomor polisi"><input value={form.plate} onChange={(e) => setForm({ ...form, plate: e.target.value })} placeholder="Opsional" /></Field>
            </div>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">Catat Masuk</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

function Facilities({ user, toast }) {
  const [facilities, setFacilities] = useState([])
  const [page, setPage] = useState(1)
  const [form, setForm] = useState(null)
  const [facilityForm, setFacilityForm] = useState(null)
  const { data, error, reload } = useList(`/bookings?page=${page}&per_page=10`)
  // Kolom Aksi hanya tampil bila ada pemesanan yang bisa dibatalkan
  // penampil (admin semua, warga/bendahara miliknya sendiri).
  const showBookingAction = (data?.items || []).some((b) => user.role === 'admin' || b.user_id === user.id)

  const loadFacilities = useCallback(() => {
    api('/facilities').then((d) => setFacilities(d.items)).catch(() => {})
  }, [])
  useEffect(loadFacilities, [loadFacilities])

  async function saveBooking(e) {
    e.preventDefault()
    try {
      await api('/bookings', { method: 'POST', body: JSON.stringify({ ...form, facility_id: Number(form.facility_id), participants: Number(form.participants || 1) }) })
      toast('Fasilitas berhasil dipesan.')
      setForm(null); reload()
    } catch (err) { toast(err.message) }
  }
  async function saveFacility(e) {
    e.preventDefault()
    try {
      await api('/facilities', { method: 'POST', body: JSON.stringify({ ...facilityForm, capacity: Number(facilityForm.capacity || 0) }) })
      toast('Fasilitas ditambahkan.')
      setFacilityForm(null); loadFacilities()
    } catch (err) { toast(err.message) }
  }
  async function cancel(b) {
    if (!confirm(`Batalkan pemesanan ${b.facility_name} pada ${dateLabel(b.date)}?`)) return
    try { await api(`/bookings/${b.id}/cancel`, { method: 'POST' }); toast('Pemesanan dibatalkan.'); reload() } catch (err) { toast(err.message) }
  }

  return (
    <div>
      <div className="cards">
        {facilities.map((f, i) => (
          <div key={f.id} className="card stat-card static">
            <div className="facility-card-head">
              <RowNo n={i + 1} />
              <ActionMenu
                label={`Aksi untuk fasilitas ${f.name}`}
                items={[{ label: 'Pesan', onClick: () => setForm({ facility_id: f.id, title: '', date: localDateStr(), start_time: '19:00', end_time: '21:00', participants: 1 }) }]}
              />
            </div>
            <strong>{f.name}</strong>
            <span className="muted">{f.description}</span>
            <small className="muted">Kapasitas {f.capacity} orang</small>
          </div>
        ))}
      </div>
      <div className="card">
        <div className="toolbar">
          <p className="muted toolbar-note">{user.role === 'warga' ? 'Pemesanan Anda.' : 'Semua pemesanan aktif.'} Jadwal yang bentrok otomatis ditolak.</p>
          {user.role === 'admin' && <button className="btn btn-ghost" onClick={() => setFacilityForm({ name: '', description: '', capacity: '' })}>Tambah Fasilitas</button>}
        </div>
        {error && <div className="alert">{error}</div>}
        <div className="table-wrap">
          <table className="table-bookings">
            <thead><tr><th className="col-no">No</th><th>Fasilitas</th><th>Acara</th><th>Tanggal</th><th>Jam</th><th>Peserta</th><th>Dipesan oleh</th>{showBookingAction && <th className="col-action">Aksi</th>}</tr></thead>
            <tbody>
              {!data && !error && <LoadingRow colSpan={showBookingAction ? 8 : 7} label="Memuat data..." />}
              {(data?.items || []).map((b, i) => (
                <tr key={b.id}>
                  <td className="col-no">{rowNumber(data, i)}</td>
                  <td><strong>{b.facility_name}</strong></td><td>{b.title}</td>
                  <td>{dateLabel(b.date)}</td><td>{b.start_time} sampai {b.end_time}</td>
                  <td>{b.participants || 1} orang</td>
                  <td>{b.booked_by || '-'}</td>
                  {showBookingAction && (
                    <td className="actions">
                      {(user.role === 'admin' || b.user_id === user.id) && (
                        <ActionMenu
                          label={`Aksi untuk pemesanan ${b.facility_name}, ${b.title}`}
                          items={[{ label: 'Batalkan', danger: true, onClick: () => cancel(b) }]}
                        />
                      )}
                    </td>
                  )}
                </tr>
              ))}
              {data && data.items.length === 0 && <EmptyRow colSpan={showBookingAction ? 8 : 7} title="Belum ada pemesanan" note="Pemesanan fasilitas akan tampil di sini." />}
            </tbody>
          </table>
        </div>
        <Pagination data={data} onPage={setPage} />
      </div>
      {form && (
        <Modal title="Pesan Fasilitas" onClose={() => setForm(null)}>
          <form className="form" onSubmit={saveBooking}>
            <Field label="Fasilitas">
              <select value={form.facility_id} onChange={(e) => setForm({ ...form, facility_id: e.target.value })} required>
                {facilities.map((f) => <option key={f.id} value={f.id}>{f.name}</option>)}
              </select>
            </Field>
            <Field label="Nama acara"><input value={form.title} maxLength={150} onChange={(e) => setForm({ ...form, title: e.target.value })} placeholder="Contoh: Arisan RT" required /></Field>
            <Field label="Jumlah peserta (tidak melebihi kapasitas fasilitas)">
              <input type="number" min="1" max="100000" value={form.participants} onChange={(e) => setForm({ ...form, participants: e.target.value })} required />
            </Field>
            <Field label="Tanggal"><input type="date" value={form.date} onChange={(e) => setForm({ ...form, date: e.target.value })} required /></Field>
            <div className="form-row">
              <Field label="Jam mulai"><input type="time" value={form.start_time} onChange={(e) => setForm({ ...form, start_time: e.target.value })} required /></Field>
              <Field label="Jam selesai"><input type="time" value={form.end_time} onChange={(e) => setForm({ ...form, end_time: e.target.value })} required /></Field>
            </div>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">Pesan</button>
            </div>
          </form>
        </Modal>
      )}
      {facilityForm && (
        <Modal title="Tambah Fasilitas" onClose={() => setFacilityForm(null)}>
          <form className="form" onSubmit={saveFacility}>
            <Field label="Nama fasilitas"><input value={facilityForm.name} maxLength={100} onChange={(e) => setFacilityForm({ ...facilityForm, name: e.target.value })} required /></Field>
            <Field label="Keterangan"><input value={facilityForm.description} maxLength={1000} onChange={(e) => setFacilityForm({ ...facilityForm, description: e.target.value })} /></Field>
            <Field label="Kapasitas orang"><input type="number" min="1" max="100000" value={facilityForm.capacity} onChange={(e) => setFacilityForm({ ...facilityForm, capacity: e.target.value })} required /></Field>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setFacilityForm(null)}>Batal</button>
              <button className="btn btn-primary">Simpan</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

function Finance({ user, toast }) {
  const [month, setMonth] = useState(currentPeriod())
  const [summary, setSummary] = useState(null)
  const [page, setPage] = useState(1)
  const [form, setForm] = useState(null)
  const { data, error, reload } = useList(`/expenses?month=${month}&page=${page}&per_page=10`)

  const [summaryError, setSummaryError] = useState('')
  const loadSummary = useCallback(() => {
    api(`/finance/summary?month=${month}`)
      .then((d) => { setSummary(d); setSummaryError('') })
      .catch((e) => { setSummary(null); setSummaryError(e.message) })
  }, [month])
  useEffect(loadSummary, [loadSummary])

  async function save(e) {
    e.preventDefault()
    try {
      await api('/expenses', { method: 'POST', body: JSON.stringify({ ...form, amount: Number(form.amount) }) })
      toast('Pengeluaran tercatat.')
      setForm(null); reload(); loadSummary()
    } catch (err) { toast(err.message) }
  }
  async function remove(x) {
    if (!confirm(`Hapus pengeluaran "${x.description}"?`)) return
    try { await api(`/expenses/${x.id}`, { method: 'DELETE' }); toast('Pengeluaran dihapus.'); reload(); loadSummary() } catch (err) { toast(err.message) }
  }
  async function downloadCsv() {
    try {
      const res = await fetch(`${API}/finance/export.csv?month=${month}`, { headers: { Authorization: `Bearer ${getToken()}` } })
      if (!res.ok) throw new Error('Gagal mengunduh laporan.')
      const blob = await res.blob()
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `keuangan-hunara-${month}.csv`
      a.click()
      URL.revokeObjectURL(url)
    } catch (err) { toast(err.message) }
  }

  return (
    <div>
      <div className="toolbar">
        <MonthPicker label="Bulan laporan" value={month} onChange={(v) => { setMonth(v); setPage(1) }} />
        <button className="btn btn-ghost" onClick={downloadCsv}>Unduh CSV {periodLabel(month)}</button>
        <button className="btn btn-primary" onClick={() => setForm({ date: localDateStr(), category: 'Operasional', description: '', amount: '' })}>Catat Pengeluaran</button>
      </div>
      {summaryError && <div className="alert">{summaryError}</div>}
      {summary && (
        <div className="cards cards-4">
          <div className="card stat-card static tone-lime"><span className="stat-top"><span className="stat-icon"><Icon name="wallet" size={19} /></span><span className="stat-label">Pemasukan iuran {periodLabel(month)}</span></span><strong className="stat-value">{rupiah(summary.income)}</strong></div>
          <div className="card stat-card static tone-warn"><span className="stat-top"><span className="stat-icon"><Icon name="clipboard" size={19} /></span><span className="stat-label">Pengeluaran {periodLabel(month)}</span></span><strong className="stat-value">{rupiah(summary.expense)}</strong></div>
          <div className="card stat-card static tone-navy"><span className="stat-top"><span className="stat-icon"><Icon name="chart" size={19} /></span><span className="stat-label">Selisih bulan ini</span></span><strong className="stat-value">{rupiah(summary.balance)}</strong></div>
          <div className="card stat-card static tone-danger"><span className="stat-top"><span className="stat-icon"><Icon name="alert" size={19} /></span><span className="stat-label">Total tunggakan</span></span><strong className="stat-value">{rupiah(summary.arrears)}</strong></div>
        </div>
      )}
      <div className="card">
        <h3>Pengeluaran {periodLabel(month)}</h3>
        {error && <div className="alert">{error}</div>}
        <div className="table-wrap">
          <table className="table-expenses">
            <thead><tr><th className="col-no">No</th><th>Tanggal</th><th>Kategori</th><th>Keterangan</th><th>Nominal</th><th className="col-action">Aksi</th></tr></thead>
            <tbody>
              {!data && !error && <LoadingRow colSpan={6} label="Memuat data..." />}
              {(data?.items || []).map((x, i) => (
                <tr key={x.id}>
                  <td className="col-no">{rowNumber(data, i)}</td>
                  <td>{dateLabel(x.date)}</td><td>{x.category}</td><td>{x.description}</td>
                  <td>{rupiah(x.amount)}</td>
                  <td className="actions">
                    <ActionMenu
                      label={`Aksi untuk pengeluaran ${x.description}`}
                      items={[{ label: 'Hapus', danger: true, onClick: () => remove(x) }]}
                    />
                  </td>
                </tr>
              ))}
              {data && data.items.length === 0 && <EmptyRow colSpan={6} title="Belum ada pengeluaran bulan ini" note="Pengeluaran yang dicatat akan tampil di sini." />}
            </tbody>
          </table>
        </div>
        <Pagination data={data} onPage={setPage} />
      </div>
      {form && (
        <Modal title="Catat Pengeluaran" onClose={() => setForm(null)}>
          <form className="form" onSubmit={save}>
            <Field label="Tanggal"><input type="date" value={form.date} onChange={(e) => setForm({ ...form, date: e.target.value })} required /></Field>
            <Field label="Kategori">
              <select value={form.category} onChange={(e) => setForm({ ...form, category: e.target.value })}>
                <option>Operasional</option><option>Keamanan</option><option>Kebersihan</option>
                <option>Listrik</option><option>Perbaikan</option><option>Lainnya</option>
              </select>
            </Field>
            <Field label="Keterangan"><input value={form.description} maxLength={300} onChange={(e) => setForm({ ...form, description: e.target.value })} required /></Field>
            <Field label="Nominal (Rp, maksimal 1 miliar)"><input type="number" min="1" max="1000000000" value={form.amount} onChange={(e) => setForm({ ...form, amount: e.target.value })} required /></Field>
            <div className="form-actions">
              <button type="button" className="btn btn-ghost" onClick={() => setForm(null)}>Batal</button>
              <button className="btn btn-primary">Simpan</button>
            </div>
          </form>
        </Modal>
      )}
    </div>
  )
}

function Account({ user, toast, onUserUpdate, theme, onToggleTheme }) {
  const [pw, setPw] = useState({ current_password: '', new_password: '', confirm: '' })
  const [codeInfo, setCodeInfo] = useState(null)
  const [recoveryPw, setRecoveryPw] = useState('')
  const [users, setUsers] = useState(null)
  const [houses, setHouses] = useState([])
  const [newUser, setNewUser] = useState({ name: '', username: '', password: '', role: 'warga', house_id: '' })
  const [avatarBusy, setAvatarBusy] = useState(false)
  const [deleteTarget, setDeleteTarget] = useState(null)
  const [deleteError, setDeleteError] = useState('')
  const [deleteBusy, setDeleteBusy] = useState(false)
  const [userQuery, setUserQuery] = useState('')
  const [userPage, setUserPage] = useState(1)

  const loadUsers = useCallback(() => {
    if (user.role !== 'admin') return
    api('/admin/users').then((d) => setUsers(d.items)).catch(() => {})
    fetchHouseOptions().then(setHouses).catch(() => {})
  }, [user.role])
  useEffect(loadUsers, [loadUsers])

  async function uploadAvatar(file) {
    if (!file) return
    setAvatarBusy(true)
    try {
      const avatarData = await readAvatarFile(file)
      const r = await api('/account/avatar', {
        method: 'POST',
        body: JSON.stringify({ avatar_data: avatarData })
      })
      if (r.user && onUserUpdate) onUserUpdate(r.user)
      toast(r.message || 'Foto profil terpasang.')
    } catch (err) { toast(err.message) } finally { setAvatarBusy(false) }
  }
  async function removeAvatar() {
    if (!confirm('Hapus foto profil Anda?')) return
    setAvatarBusy(true)
    try {
      const r = await api('/account/avatar', { method: 'DELETE' })
      if (r.user && onUserUpdate) onUserUpdate(r.user)
      toast(r.message || 'Foto profil dihapus.')
    } catch (err) { toast(err.message) } finally { setAvatarBusy(false) }
  }
  async function uploadUserAvatar(u, file) {
    if (!file) return
    try {
      const avatarData = await readAvatarFile(file)
      const r = await api(`/admin/users/${u.id}/avatar`, {
        method: 'POST',
        body: JSON.stringify({ avatar_data: avatarData })
      })
      toast(r.message || `Foto profil ${u.username} terpasang.`)
      if (u.id === user.id && onUserUpdate) {
        const me = await api('/me').catch(() => null)
        if (me?.user) onUserUpdate(me.user)
      }
      loadUsers()
    } catch (err) { toast(err.message) }
  }
  async function removeUserAvatar(u) {
    if (!confirm(`Hapus foto profil ${u.username}?`)) return
    try {
      const r = await api(`/admin/users/${u.id}/avatar`, { method: 'DELETE' })
      toast(r.message || `Foto profil ${u.username} dihapus.`)
      if (u.id === user.id && onUserUpdate) {
        const me = await api('/me').catch(() => null)
        if (me?.user) onUserUpdate(me.user)
      }
      loadUsers()
    } catch (err) { toast(err.message) }
  }

  async function changePassword(e) {
    e.preventDefault()
    if (pw.new_password !== pw.confirm) { toast('Kata sandi baru dan ulangi kata sandi tidak sama.'); return }
    try {
      const r = await api('/account/change-password', { method: 'POST', body: JSON.stringify(pw) })
      toast(r.message)
      setPw({ current_password: '', new_password: '', confirm: '' })
    } catch (err) { toast(err.message) }
  }
  async function toggleActive(u) {
    try {
      await api(`/admin/users/${u.id}`, { method: 'PATCH', body: JSON.stringify({ active: !u.active }) })
      toast(u.active ? `Akun ${u.username} dinonaktifkan.` : `Akun ${u.username} diaktifkan lagi.`)
      loadUsers()
    } catch (err) { toast(err.message) }
  }
  async function setPassword(u) {
    const next = prompt(`Kata sandi baru untuk ${u.username} (minimal 8 karakter):`)
    if (!next) return
    try {
      await api(`/admin/users/${u.id}`, { method: 'PATCH', body: JSON.stringify({ new_password: next }) })
      toast(`Kata sandi ${u.username} diganti. ${u.role === 'bendahara' ? 'Bendahara' : 'Warga'} itu wajib menggantinya saat masuk berikutnya, dan sesi lamanya dicabut.`)
    } catch (err) { toast(err.message) }
  }
  async function resetCode(u) {
    try {
      const r = await api(`/admin/users/${u.id}/reset-code`, { method: 'POST' })
      // Ditampilkan menetap dengan tombol salin, tidak hilang sendiri.
      setCodeInfo({ title: `Kode reset untuk ${u.username}`, code: r.code, note: r.message })
    } catch (err) { toast(err.message) }
  }
  async function makeRecoveryCode(e) {
    e.preventDefault()
    try {
      const r = await api('/account/recovery-code', { method: 'POST', body: JSON.stringify({ current_password: recoveryPw }) })
      setCodeInfo({ title: 'Kode pemulihan admin baru', code: r.code, note: r.message })
      setRecoveryPw('')
    } catch (err) { toast(err.message) }
  }
  async function deleteUser() {
    if (!deleteTarget) return
    setDeleteBusy(true); setDeleteError('')
    try {
      const r = await api(`/admin/users/${deleteTarget.id}`, { method: 'DELETE' })
      toast(r.message || `Pengguna ${deleteTarget.username} dihapus.`)
      setDeleteTarget(null)
      loadUsers()
    } catch (err) {
      // Pengaman riwayat dari server: tampilkan alasannya di modal,
      // termasuk saran menonaktifkan akun.
      setDeleteError(err.message)
    } finally { setDeleteBusy(false) }
  }
  async function createUser(e) {
    e.preventDefault()
    try {
      const body = { ...newUser, house_id: newUser.role === 'warga' ? Number(newUser.house_id) : null }
      const r = await api('/admin/users', { method: 'POST', body: JSON.stringify(body) })
      toast(`Pengguna ${r.username} dibuat sebagai ${ROLE_LABEL[r.role]}. Sampaikan kata sandi awalnya langsung ke pengguna.`)
      setNewUser({ name: '', username: '', password: '', role: 'warga', house_id: '' })
      loadUsers()
    } catch (err) { toast(err.message) }
  }

  const filteredUsers = (users || []).filter((u) => {
    const q = userQuery.trim().toLowerCase()
    if (!q) return true
    return [u.username, u.name, ROLE_LABEL[u.role], u.role, u.house_label || '']
      .some((v) => String(v).toLowerCase().includes(q))
  })
  const userPerPage = 10
  const userTotalPages = Math.max(1, Math.ceil(filteredUsers.length / userPerPage))
  const safeUserPage = Math.min(userPage, userTotalPages)
  const pagedUsers = filteredUsers.slice((safeUserPage - 1) * userPerPage, safeUserPage * userPerPage)

  return (
    <div>
      <div className="card profile-card">
        <div className="profile-card-main">
          <div className="profile-photo-block">
            <Avatar name={user.name} src={user.avatar_data} size="profile-avatar-xl" />
            <div className="profile-photo-actions">
              <label className={`btn btn-primary btn-small file-btn${avatarBusy ? ' is-disabled' : ''}`}>
                {avatarBusy ? 'Mengunggah...' : user.avatar_data ? 'Ganti Foto' : 'Unggah Foto'}
                <input
                  type="file"
                  accept="image/jpeg,image/png,image/webp,.jpg,.jpeg,.png,.webp"
                  hidden
                  disabled={avatarBusy}
                  onChange={(e) => { uploadAvatar(e.target.files[0]); e.target.value = '' }}
                />
              </label>
              {user.avatar_data && (
                <button type="button" className="btn btn-danger btn-small" disabled={avatarBusy} onClick={removeAvatar}>
                  Hapus Foto
                </button>
              )}
            </div>
            <small className="muted profile-photo-hint">JPG, PNG, atau WebP, maksimal 1 MB.</small>
          </div>
          <div className="profile-details">
            <h3 className="profile-name">{user.name}</h3>
            <dl className="profile-fields">
              <div className="profile-field">
                <dt>Nama pengguna</dt>
                <dd>@{user.username}</dd>
              </div>
              <div className="profile-field">
                <dt>Peran</dt>
                <dd>{ROLE_LABEL[user.role]}</dd>
              </div>
              <div className="profile-field">
                <dt>Rumah</dt>
                <dd>{user.house_label || 'Tidak terkait rumah'}</dd>
              </div>
              <div className="profile-field">
                <dt>Status akun</dt>
                <dd>{user.active ? 'Aktif' : 'Nonaktif'}</dd>
              </div>
            </dl>
          </div>
        </div>
      </div>
      <AppearanceCard theme={theme} onToggle={onToggleTheme} />
      <div className="card">
        <h3>Ganti kata sandi</h3>
        <p className="muted">Setelah diganti, sesi lain Anda dicabut. Sesi yang sedang Anda pakai ini tetap jalan.</p>
        <form className="form account-form" onSubmit={changePassword}>
          <Field label="Kata sandi saat ini"><input type="password" value={pw.current_password} onChange={(e) => setPw({ ...pw, current_password: e.target.value })} required /></Field>
          <div className="form-row">
            <Field label="Kata sandi baru"><input type="password" minLength={8} value={pw.new_password} onChange={(e) => setPw({ ...pw, new_password: e.target.value })} required /></Field>
            <Field label="Ulangi kata sandi baru"><input type="password" minLength={8} value={pw.confirm} onChange={(e) => setPw({ ...pw, confirm: e.target.value })} required /></Field>
          </div>
          <div className="form-actions"><button className="btn btn-primary">Ganti Kata Sandi</button></div>
        </form>
      </div>
      {codeInfo && (
        <div className="card">
          <CodePanel {...codeInfo} onClose={() => setCodeInfo(null)} />
        </div>
      )}
      {user.role === 'admin' && (
        <div className="card">
          <h3>Kode pemulihan admin</h3>
          <p className="muted">
            Kode pemulihan adalah jalan masuk kembali bila Anda lupa kata sandi admin.
            Kode dibuat saat admin pertama masuk dan hanya bisa dipakai sekali.
            Bila kode itu hilang atau sudah terpakai, buat kode baru di sini; kode lama langsung tidak berlaku.
          </p>
          <form className="form account-form" onSubmit={makeRecoveryCode}>
            <Field label="Kata sandi Anda saat ini">
              <input type="password" value={recoveryPw} onChange={(e) => setRecoveryPw(e.target.value)} required />
            </Field>
            <div className="form-actions"><button className="btn btn-primary">Buat Kode Pemulihan Baru</button></div>
          </form>
        </div>
      )}
      {user.role === 'admin' && (
        <div className="card">
          <div className="card-head">
            <div>
              <h3>Akun pengguna</h3>
              <p className="muted">Tambahkan akun Bendahara atau Warga. Warga dikaitkan ke rumahnya agar hanya melihat data rumah sendiri. Kata sandi awal yang Anda tentukan wajib diganti pemilik akun saat pertama masuk.</p>
            </div>
          </div>
          <form className="form account-form" onSubmit={createUser}>
            <div className="form-row">
              <Field label="Nama lengkap"><input value={newUser.name} maxLength={100} onChange={(e) => setNewUser({ ...newUser, name: e.target.value })} placeholder="Nama pengguna baru" required /></Field>
              <Field label="Nama pengguna"><input value={newUser.username} maxLength={32} onChange={(e) => setNewUser({ ...newUser, username: e.target.value })} placeholder="huruf kecil, tanpa spasi" required /></Field>
            </div>
            <div className="form-row">
              <Field label="Kata sandi awal"><input type="password" minLength={8} value={newUser.password} onChange={(e) => setNewUser({ ...newUser, password: e.target.value })} placeholder="Minimal 8 karakter" required /></Field>
              <Field label="Peran">
                <select value={newUser.role} onChange={(e) => setNewUser({ ...newUser, role: e.target.value, house_id: '' })}>
                  <option value="warga">Warga</option>
                  <option value="bendahara">Bendahara</option>
                </select>
              </Field>
            </div>
            {newUser.role === 'warga' && (
              <Field label="Rumah warga">
                <select value={newUser.house_id} onChange={(e) => setNewUser({ ...newUser, house_id: e.target.value })} required>
                  <option value="">Pilih rumah</option>
                  {houses.map((h) => <option key={h.id} value={h.id}>Blok {h.block} No. {h.number}</option>)}
                </select>
              </Field>
            )}
            <div className="form-actions">
              <button className="btn btn-primary btn-icon-text"><Icon name="plus" size={16} />Tambah Pengguna</button>
            </div>
          </form>
          <div className="toolbar users-toolbar">
            <input
              className="search"
              type="search"
              value={userQuery}
              onChange={(e) => { setUserQuery(e.target.value); setUserPage(1) }}
              placeholder="Cari username, nama, atau peran..."
              aria-label="Cari pengguna berdasarkan username, nama, atau peran"
            />
          </div>
          <div className="table-wrap">
            <table className="table-users">
              <thead><tr><th className="col-no">No</th><th>Pengguna</th><th>Peran</th><th>Rumah</th><th>Status</th><th className="col-action">Aksi</th></tr></thead>
              <tbody>
                {users === null && <LoadingRow colSpan={6} label="Memuat akun pengguna..." />}
                {users !== null && filteredUsers.length === 0 && <EmptyRow colSpan={6} title={userQuery ? 'Tidak ada pengguna yang cocok' : 'Belum ada akun pengguna'} note={userQuery ? 'Coba kata kunci username, nama, atau peran yang lain.' : 'Akun Bendahara dan Warga yang dibuat akan tampil di sini.'} />}
                {pagedUsers.map((u, i) => (
                  <tr key={u.id}>
                    <td className="col-no">{(safeUserPage - 1) * userPerPage + i + 1}</td>
                    <td>
                      <div className="user-cell">
                        <Avatar name={u.name} src={u.avatar_data} size="profile-avatar-sm" />
                        <div className="user-cell-text">
                          <strong>{u.name}</strong>
                          <span className="muted">@{u.username}</span>
                        </div>
                      </div>
                    </td>
                    <td>{ROLE_LABEL[u.role]}</td>
                    <td>{u.house_label || '-'}</td>
                    <td>
                      <Badge value={u.active ? 'aktif' : 'nonaktif'} />
                      {u.must_change_password && <span className="badge badge-info badge-stack">Belum ganti sandi</span>}
                    </td>
                    <td className="actions">
                      <ActionMenu
                        label={`Aksi untuk pengguna ${u.name}`}
                        header={(
                          <>
                            <Avatar name={u.name} src={u.avatar_data} size="profile-avatar-lg" />
                            <div className="action-menu-head-meta">
                              <strong>{u.name}</strong>
                              <small>{ROLE_LABEL[u.role]}{u.house_label ? `, ${u.house_label}` : ''}</small>
                              <small className="muted">@{u.username}</small>
                            </div>
                          </>
                        )}
                        items={[
                          { label: u.avatar_data ? 'Ganti Foto' : 'Unggah Foto', file: { accept: 'image/jpeg,image/png,image/webp,.jpg,.jpeg,.png,.webp', onFile: (file) => uploadUserAvatar(u, file) } },
                          u.avatar_data && { label: 'Hapus Foto', onClick: () => removeUserAvatar(u) },
                          u.id !== user.id && { label: 'Ganti Sandi', dividerBefore: true, onClick: () => setPassword(u) },
                          u.role !== 'admin' && { label: 'Kode Reset', onClick: () => resetCode(u) },
                          u.id !== user.id && { label: u.active ? 'Nonaktifkan' : 'Aktifkan', danger: u.active, onClick: () => toggleActive(u) },
                          u.id !== user.id && { label: 'Hapus', danger: true, dividerBefore: true, onClick: () => { setDeleteError(''); setDeleteTarget(u) } }
                        ]}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <Pagination
            data={{ total: filteredUsers.length, page: safeUserPage, total_pages: userTotalPages }}
            onPage={setUserPage}
          />
        </div>
      )}
      {deleteTarget && (
        <Modal title="Hapus Pengguna" onClose={() => setDeleteTarget(null)}>
          <p>
            Hapus akun <strong>{deleteTarget.name}</strong> (@{deleteTarget.username}, {ROLE_LABEL[deleteTarget.role]})?
            Akun ini tidak bisa masuk lagi dan tindakan ini tidak bisa dibatalkan.
          </p>
          <p className="muted">
            Pengguna yang punya riwayat penting (pembayaran, laporan, pemesanan, pengumuman, atau pengeluaran)
            tidak bisa dihapus agar catatan tetap utuh. Untuk mereka, nonaktifkan akunnya saja.
          </p>
          {deleteError && <div className="alert">{deleteError}</div>}
          <div className="form-actions">
            <button type="button" className="btn btn-ghost" onClick={() => setDeleteTarget(null)}>Batal</button>
            <button type="button" className="btn btn-danger" disabled={deleteBusy} onClick={deleteUser}>
              {deleteBusy ? 'Menghapus...' : 'Ya, Hapus Pengguna'}
            </button>
          </div>
        </Modal>
      )}
    </div>
  )
}
