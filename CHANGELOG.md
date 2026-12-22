# Changelog AgyHost

## v0.2.0 — 22 Des 2026

- **Fast switch account**: profil terpisah per akun. Akun utama =
  perilaku lama persis (login+data Antigravity resmi kebawa). Profil
  tambahan punya home sendiri di
  `%LOCALAPPDATA%\AgyHost\profiles\<slug>\home`; token+state core
  terisolasi per profil, login sekali per akun. Pemilih akun di splash
  bila >1 profil, **Ctrl+Shift+A** di UI core untuk ganti akun tanpa
  restart exe (core dimatikan bersih, spawn ulang port+csrf baru).
  Tambah/hapus profil dari pemilih (hapus dengan konfirmasi; Akun
  utama tidak bisa dihapus). CLI `--profile <slug>` dan
  `--list-profiles`.
- **Auto-provision core saat first-run**: ZIP tetap tidak berisi
  `language_server` Google. Bila core belum ada, tombol "Download
  core resmi" mengunduh installer Windows x64 resmi langsung dari
  antigravity.google (URL di-parse dari halaman download resmi,
  fallback feed rilis hub; divalidasi ketat), progres % di splash,
  verifikasi Authenticode harus Valid + signer O=Google LLC (gagal =
  file dihapus, tidak dijalankan), install silent per-user `/S`,
  installer sementara dihapus, lalu AgyHost jalan sendiri. Fallback:
  buka halaman download resmi + Coba lagi.
- Shim: csrf dibaca per-spawn (query URL + fragment runtime), info
  profil aktif, storage localStorage ber-prefix profil, shortcut
  Ctrl+Shift+A.
- Belum terverifikasi di LOQ: UI kebuka penuh, login profil baru,
  switch saat jalan, auto-provision end-to-end, RAM total.

## v0.1.1 — 22 Des 2026

- Probe skema http/https port core sebelum navigasi (fix
  `ERR_SSL_PROTOCOL_ERROR` dari tes LOQ pertama: core melayani plain
  HTTP).
- Splash gelap gaya Antigravity + ikon orbit+A sendiri, halaman error
  inline, judul jendela "Antigravity".

## v0.1 — 22 Des 2026

- Host Rust pertama (wry/tao + WebView2) menjalankan core
  `language_server` dari instalasi Antigravity resmi dengan flag
  resmi, shim bridge, job object anti-orphan, peringatan core
  <2.40.1 soal bug SSD.
