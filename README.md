<p align="center">
  <img src="frontend/public/logo.png" alt="Logo Hunara Residence" width="120">
</p>

<h1 align="center">Hunara Residence</h1>

Sistem manajemen perumahan sederhana untuk pengelola, bendahara, dan warga. Hunara Residence membantu mencatat data rumah dan penghuni, membuat tagihan iuran bulanan, mencatat pembayaran, menerbitkan pengumuman, menerima laporan warga, dan mengatur jadwal ronda serta kegiatan lingkungan.

![Halaman masuk Hunara Residence](docs/screenshots/desktop.png)

## Fitur

- **Masuk dengan peran**: Admin Pengelola, Bendahara, dan Warga. Kata sandi disimpan ter-hash dengan Argon2 dan sesi memakai token acak yang kedaluwarsa dalam 7 hari.
- **Dashboard ringkasan**: kartu ringkasan berikon (jumlah rumah, rumah dihuni dan kosong, jumlah penghuni, iuran terkumpul bulan ini, tunggakan, dan laporan yang masih terbuka), grafik iuran 6 bulan terakhir yang membandingkan pemasukan terkumpul, tunggakan, dan target tagihan per bulan, serta panel tunggakan berisi total, jumlah tagihan dan rumah yang menunggak, periode tertua, dan rincian per bulan. Warga melihat ringkasan, grafik, dan tunggakan rumahnya sendiri saja.
- **Data rumah**: blok, nomor, status dihuni atau kosong yang mengikuti penghuni secara otomatis, catatan, penghuni, pencarian, dan pagination. Admin dapat menambah, mengubah, dan menghapus; rumah yang masih terkait penghuni, tagihan, kendaraan, tamu, akun warga, laporan, atau pemesanan tidak bisa dihapus dan alasannya ditampilkan.
- **Data penghuni**: nama, rumah, telepon, status pemilik atau penyewa, pencarian, dan pagination. Admin dapat menambah, mengubah, dan menghapus.
- **Iuran**: buat tagihan bulanan untuk semua rumah yang dihuni dalam sekali klik, catat pembayaran (tunai, transfer, QRIS, lainnya), batalkan status lunas (riwayat pembayaran terkait ikut dibatalkan), status lunas atau belum bayar, daftar tunggakan, filter blok dinamis dari data rumah, dan ringkasan pemasukan sederhana. Transisi pembayaran dijaga server agar klik ganda tidak membuat pembayaran dobel.
- **Pengumuman warga**: admin dan bendahara menerbitkan pengumuman, semua peran dapat membacanya, admin dapat menghapus.
- **Laporan dan keluhan warga**: warga membuat laporan, statusnya baru, diproses, atau selesai, dan admin yang mengubah statusnya. Saat membuat atau mengedit laporan, pemilik/admin dapat melampirkan satu foto/file bukti opsional (JPG, PNG, WebP, atau PDF, maksimal 5 MB; isi file divalidasi magic bytes di server). Foto dapat dilihat besar dan PDF dibuka/diunduh dari daftar laporan; lampiran hanya dapat diakses pemilik laporan dan admin (bendahara hanya bila ia pemiliknya), dan ikut terhapus bila laporannya dihapus.
- **Jadwal ronda dan kegiatan**: daftar jadwal dengan tanggal, waktu, lokasi, dan penanggung jawab. Admin dapat menambah, mengubah, dan menghapus.
- **Penegakan peran di server**: warga hanya dapat melihat data rumahnya sendiri, tagihannya sendiri, pengumuman, jadwal, dan laporannya sendiri. Bendahara fokus pada iuran dan hanya dapat melihat data lain. Semua aturan ini diperiksa di backend, bukan hanya disembunyikan di antarmuka.
- **Keamanan akun**: kata sandi awal admin dan pengguna baru wajib diganti saat pertama masuk (ditegakkan server), ganti kata sandi mencabut sesi lain, percobaan masuk yang gagal berulang dikunci sementara, dan CORS dibatasi ke asal lokal pengembangan. Lupa kata sandi memakai kode reset 6 angka dari admin untuk pengguna biasa, sedangkan admin tunggal memakai kode pemulihan sekali pakai yang dibuat saat pertama masuk dan ditampilkan dengan tombol salin untuk disimpan (tidak ada email yang dikirim; kode pemulihan baru bisa dibuat dari menu Akun Saya dan kode lama langsung tidak berlaku). Admin dapat menambah akun Bendahara dan Warga dari menu Akun Saya, mengaitkan warga ke rumahnya, menonaktifkan akun, mengganti kata sandi awal, dan membuat kode reset yang ditampilkan menetap dengan tombol salin.
- **Foto profil**: foto profil Admin Pengelola memakai logo Hunara. Setiap pengguna dapat mengunggah, mengganti, dan menghapus foto profilnya dari menu Akun Saya (JPG, PNG, atau WebP, maksimal 1 MB; isi gambar divalidasi di server, bukan hanya nama file). Foto tampil di kartu profil dan menu profil pojok atas, yang juga menjadi satu-satunya tempat tombol Keluar; bila belum ada foto, inisial nama yang ditampilkan. Hanya pemilik akun atau admin yang dapat mengubah foto profil, dan admin dapat memasang atau menghapus foto pengguna lain dari daftar akun pengguna.
- **Pembayaran iuran dengan bukti**: warga mengunggah bukti transfer yang divalidasi isi gambar sungguhannya (PNG/JPG/WebP, maksimal 2 MB), bendahara atau admin menerima atau menolaknya, status tagihan mengikuti, dan riwayat pembayaran tersimpan. Bukti untuk tagihan yang sudah lunas tidak bisa diterima dobel. Panduan QRIS masih manual dengan gambar QR contoh yang jelas bukan QRIS asli, belum terhubung payment gateway.
- **Notifikasi dalam aplikasi**: lonceng berisi tagihan baru, pembayaran terverifikasi atau ditolak, pengumuman, dan perubahan status laporan. Pengingat tunggakan dapat dibuka sebagai tautan WhatsApp siap kirim, bukan pengiriman otomatis.
- **Kendaraan dan tamu**: kendaraan penghuni terdaftar per rumah, tamu dicatat masuk dan keluar untuk keamanan.
- **Pemesanan fasilitas**: balai warga, lapangan, taman, dan fasilitas lain, dengan validasi tanggal dan jam (tanggal lampau atau ngawur ditolak) serta penolakan otomatis bila jadwal bentrok. Daftar jadwal dan pemesanan menampilkan yang mendatang lebih dulu.
- **Laporan keuangan**: pemasukan iuran dan pengeluaran per bulan, selisih, tunggakan, dan unduh CSV untuk rapat warga. Tanggal pengeluaran dan bulan laporan divalidasi, dan CSV aman dari formula injection spreadsheet.
- **Impor dan foto**: impor penghuni dari CSV berformat nama,blok,nomor,telepon,status (pemisah koma maupun titik koma Excel didukung, nama bertanda kutip ditangani, baris duplikat dilewati dengan laporan per baris), serta foto rumah yang divalidasi isi gambarnya dan dapat diunggah admin.
- **Pencarian menyeluruh dan filter blok**: cari rumah, penghuni, pengumuman, kendaraan, tamu, dan fasilitas dari bilah atas, filter tunggakan per blok di halaman iuran.
- **Antarmuka Bahasa Indonesia** yang responsif untuk ponsel, tablet, dan desktop, dengan logo Hunara Residence (lengkung pintu navy dengan daun hijau lime), sidebar terang berkelompok (Utama, Keuangan, Warga, Lingkungan) dengan menu aktif hijau lime, aksen navy dan hijau daun lime, tabel lega dengan badge status berwarna, keadaan kosong dan loading yang jelas di semua daftar, serta mode gelap dengan saklar di kartu Tampilan pada halaman Akun Saya yang pilihannya tersimpan di peramban.

## Teknologi

- **Backend**: Rust dengan framework Axum, database SQLite lokal melalui rusqlite, hash kata sandi Argon2.
- **Frontend**: React JavaScript dengan Vite. Hasil build frontend disajikan langsung oleh server Rust, jadi cukup satu proses yang berjalan.

## Cara menjalankan

Syarat: Rust (cargo) dan Node.js beserta npm.

1. Build frontend:

   ```bash
   cd frontend
   npm install
   npm run build
   cd ..
   ```

2. Jalankan server:

   ```bash
   cargo run
   ```

3. Buka http://localhost:8080 di browser.

Saat pertama kali berjalan pada instalasi baru, server membuat database SQLite di `data/hunara.db` dan mengisinya dengan data contoh bersih: total 6 pengguna (1 admin awal ditambah 5 pengguna contoh di luar admin, lihat daftar akun di bawah), 4 rumah Blok A No. 1-4, 4 penghuni, dan 8 tagihan iuran sebesar Rp150.000 per rumah untuk bulan ini dan bulan lalu (sebagian lunas, sebagian menjadi tunggakan). Pengumuman, laporan, jadwal, kendaraan, tamu, fasilitas, pemesanan, pengeluaran, pembayaran, dan notifikasi mulai kosong. Semua nama, nomor telepon, dan nominal pada data contoh adalah contoh belaka.

Pengaturan lewat environment variable:

- `PORT`: port server, bawaan `8080`.
- `DATABASE_PATH`: lokasi file database SQLite, bawaan `data/hunara.db`.

Untuk mengulang dari data contoh yang bersih pada instalasi baru, matikan server lalu hapus file `data/hunara.db` dan jalankan lagi. Cara ini menghapus seluruh data termasuk akun admin yang sudah ada, lalu membuat admin awal instalasi baru; jangan lakukan pada database yang admin dan datanya masih ingin dipertahankan.

### Mode pengembangan frontend

Jalankan backend dengan `cargo run`, lalu di terminal lain:

```bash
cd frontend
npm run dev
```

Frontend pengembangan berjalan di http://localhost:5173 dan meneruskan permintaan `/api` ke backend di port 8080.

## Akun awal

Instalasi baru mulai dengan total 6 pengguna: satu akun admin awal, ditambah lima pengguna contoh di luar admin (satu bendahara dan empat warga) agar bisa langsung dicoba. Halaman masuk tidak menampilkan akun contoh apa pun. Kata sandi awal admin adalah `admin123`, sedangkan kelima pengguna contoh memakai kata sandi awal yang sama, yaitu `hunara123`; semuanya wajib mengganti kata sandi awal saat pertama masuk. Pada database yang sudah ada, seed tidak membuat ulang atau mengubah akun admin yang sudah ada beserta kata sandinya. Pengguna contoh yang dihapus admin tidak dibuat lagi saat server dijalankan ulang.

| Peran | Nama | Nama pengguna | Kata sandi awal | Rumah |
| --- | --- | --- | --- | --- |
| Admin Pengelola (admin awal instalasi baru) | Admin Pengelola | `admin` | `admin123` | — |
| Bendahara (contoh) | Ratna Puspita | `ratna.puspita` | `hunara123` | — |
| Warga (contoh) | Budi Santoso | `budi.santoso` | `hunara123` | Blok A No. 1 |
| Warga (contoh) | Siti Rahmawati | `siti.rahmawati` | `hunara123` | Blok A No. 2 |
| Warga (contoh) | Andi Pratama | `andi.pratama` | `hunara123` | Blok A No. 3 |
| Warga (contoh) | Dewi Lestari | `dewi.lestari` | `hunara123` | Blok A No. 4 |

Saat admin pertama masuk, Hunara menampilkan kode pemulihan sekali pakai dengan tombol salin; simpan kode itu di tempat aman karena itulah jalan masuk kembali bila kata sandi admin lupa, lalu ganti kata sandi awal yang memang wajib diganti sebelum bisa memakai Hunara. Akun Bendahara dan Warga berikutnya dibuat admin dari menu Akun Saya, dengan kata sandi awal yang ditentukan admin, disampaikan langsung ke penggunanya, dan wajib diganti pemilik akun saat pertama masuk. Warga wajib dikaitkan ke rumahnya saat akun dibuat. Sebelum dipakai untuk data warga sungguhan, hapus atau nonaktifkan kelima pengguna contoh di luar admin di atas, dan pastikan kata sandi admin sudah diganti dari kata sandi awalnya.

## Struktur proyek

```text
hunara-residence/
  Cargo.toml            Konfigurasi dan dependensi Rust
  src/
    main.rs             Backend Axum: API, autentikasi, peran, seed data contoh
  frontend/
    package.json        Dependensi React dan Vite
    vite.config.js      Konfigurasi Vite dan proxy API untuk mode pengembangan
    index.html          Halaman utama frontend
    src/
      main.jsx          Titik masuk React
      App.jsx           Seluruh halaman: masuk, dashboard, rumah, penghuni,
                        iuran, pengumuman, laporan, jadwal, kendaraan dan
                        tamu, fasilitas, keuangan, akun, dan notifikasi
      styles.css        Gaya antarmuka
    dist/               Hasil build frontend (dibuat oleh npm run build)
  data/
    hunara.db           Database SQLite lokal (dibuat otomatis)
  docs/
    screenshots/
      desktop.png       Tangkapan layar halaman masuk
  README.md
  LICENSE
```

## Lisensi

Proyek ini memakai lisensi MIT. Lihat berkas [LICENSE](LICENSE).
