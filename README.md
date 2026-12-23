# Rustivity (AgyHost) — Antigravity versi host Rust

[![Release](https://img.shields.io/github/v/release/yogaxdd/antigravity-rust?include_prereleases&label=release)](https://github.com/yogaxdd/antigravity-rust/releases)
[![Build Windows](https://github.com/yogaxdd/antigravity-rust/actions/workflows/build-windows.yml/badge.svg)](https://github.com/yogaxdd/antigravity-rust/actions/workflows/build-windows.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Rustivity** adalah nama tampilan AgyHost: host Rust ringan
pengganti Electron untuk Antigravity di Windows. Menu bar UI
menampilkan **Rustivity**, judul jendela **Rustivity (AgyHost)**,
dan item versi di menu menampilkan versi host + versi core
(mis. `Rustivity v0.3.6 · Core 2.42.0.0`).
UI-nya tetap UI Antigravity asli, core-nya tetap core resmi Google,
yang dibuang cuma lapis Electron-nya yang berat.

![Ikon AgyHost](assets/icon.png)

> **Bukan produk resmi Google.** Ini project komunitas/unofficial.
> Antigravity, `language_server`, model, login Google, dan kuota
> tetap milik Google sepenuhnya. Repo/ZIP ini **tidak berisi binary
> Google apa pun**.


> Catatan jendela console: AgyHost tidak membuka jendela cmd.
> Semua proses anak host (core, curl, PowerShell, reg, installer)
> dijalankan tersembunyi (`CREATE_NO_WINDOW`). Yang masih bisa
> muncul adalah sidecar yang di-spawn core Google sendiri, di
> luar kendali host, dan jendela browser/folder/log yang memang
> kamu minta buka.

## Ini apa, bedanya apa?

Antigravity resmi itu dua lapis:

1. **Host Electron** — jendela app-nya. Ini yang berat.
2. **Core `language_server.exe`** — binary Go tertutup milik Google.
   Ini otaknya: agent, tool, login, kuota, dan UI web-nya disajikan
   dari sini.

AgyHost mengganti lapis pertama saja dengan host Rust kecil
(wry/tao + WebView2 bawaan Windows), lalu menjalankan core resmi
yang sama dengan flag yang sama seperti host Electron. Jadi yang
kamu lihat tetap Antigravity beneran, bukan tiruan.

|  | Antigravity resmi | AgyHost | Antigravity-Manager |
|---|---|---|---|
| Host | Electron | Rust + WebView2 | Tauri (manager terpisah) |
| Core agent | `language_server` Google | sama persis | app resmi tetap jalan |
| Login/token | dipegang core | dipegang core per profil, host tidak membaca token | manager OAuth sendiri + menyimpan refresh token |
| Switch akun | logout/login manual | account manager satu klik, core di-refresh | satu klik, kredensial disuntikkan ke client resmi + app di-restart |
| Dashboard kuota/rotasi | tidak | tidak (butuh memegang token) | ya |
| API gateway buat client lain | tidak | tidak | ya |

Singkatnya: Manager itu manajer pool akun + gateway. AgyHost itu
pengganti host-nya biar ringan, dengan flow switch akun yang dibuat
mirip secara UX tapi tanpa host ikut memegang token.

## Download

Ambil ZIP portable terbaru dari
**[GitHub Releases](https://github.com/yogaxdd/antigravity-rust/releases)**,
ekstrak, jalankan `AgyHost.exe`. Isi ZIP cuma `AgyHost.exe` +
README + CHANGELOG, ukurannya ratusan KB karena core Google memang
tidak ikut dibundel (lihat first-run di bawah).

Syarat: **Windows 10/11 64-bit** dengan WebView2 Runtime
(bawaan Windows 11; di Windows 10 install dari Microsoft bila belum ada).

## First-run

Ada dua kasus, dua-duanya tanpa download Antigravity manual:

- **Antigravity resmi sudah terinstall** — AgyHost langsung menemukan
  core-nya (`%LOCALAPPDATA%\Programs\Antigravity\resources\bin\language_server.exe`
  atau layout lama di `resources\app\extensions\antigravity\bin\`),
  akun utama langsung kebawa login + percakapannya. Rasanya full pack.
- **Belum punya Antigravity sama sekali** — splash first-run
  menampilkan tombol **Download core resmi**. Klik itu, AgyHost
  mengunduh installer Windows x64 resmi langsung dari Google
  (URL divalidasi ketat ke bucket resmi Google), memverifikasi tanda
  tangan Authenticode harus **Valid + signer Google LLC** sebelum
  menjalankan apa pun (gagal = file dihapus), menginstallnya silent
  per-user, lalu langsung jalan dan menampilkan layar login.
  Unduhan hanya atas klik kamu, tidak pernah diam-diam.

Catatan jujur: installer Google ikut memasang file Electron resmi di
disk sebagai efek samping. File itu **tidak pernah dijalankan**
AgyHost, jadi RAM yang kepakai tetap host Rust + core + WebView2.

![Splash AgyHost](docs/splash-preview.png)

## Login & switch account

Login diurus core, bukan host. Akun baru login lewat tombol
**Login with Google** di UI, OAuth dibuka di browser default
(normal, sama seperti app resmi), Google mengembalikan ke
`localhost:<port>/auth/callback` milik core yang sedang jalan.
Login sekali per akun; sesudah itu pindah akun tidak login ulang.

Sejak v0.4.1 switch account adalah **token-swap satu folder**
(kaya Antigravity Tools), bukan home terisolasi per profil:

- **Satu home/user/data folder bersama** untuk semua akun (folder
  Antigravity resmi, `--app_data_dir antigravity`), jadi project,
  conversation, dan setting sama di semua akun.
- Status login juga dibaca dari UI: email/plan tampil =
  Sudah login, walau file token core tidak ketemu. Dialog
  login belum selesai hanya muncul di layar login; core tidak
  dimatikan saat login Google berjalan tanpa konfirmasi, dan
  fallback "Copy sign-in link" / "Enter authorization code"
  tersedia bila halaman sesudah login di Chrome error.
- Yang membedakan akun hanya isi file token core
  (`jetski-standalone-oauth-token`). Klik akun tujuan = core
  dimatikan bersih, token akun sekarang di-snapshot, token akun
  tujuan diinjeksi, core di-restart, UI refresh.
- **Vault token per akun** format Antigravity Tools
  (email + refresh_token, plus byte token core sebagai fallback
  injeksi karena format file token core tidak terdokumentasi) di
  `%LOCALAPPDATA%\AgyHost\tokens\<slug>.bin`, terenkripsi
  **DPAPI user-scope** (hanya user Windows kamu yang bisa
  mendekripsi). Host menyalin byte token apa adanya: tidak pernah
  parse, log, atau menampilkan isinya. Badge "Sudah login" dari
  keberadaan vault / token aktif akun itu.
- **Import JSON Antigravity Tools** dari file di account manager:
  array berisi objek `email` + `refresh_token`. Account manager
  menampilkan email akun. Import hanya dari file, jangan tempel
  token di chat.
- **Tambah akun**: token akun sekarang disimpan ke vault-nya,
  semua kandidat token aktif dihapus dan diverifikasi hilang,
  core restart wajib sampai layar login Welcome to Rustivity.
  Badge Belum login sampai login baru; email kartu hanya berubah
  sesudah login baru di layar login akun itu. Snapshot token
  hanya untuk email signed-in yang sama dengan email terikat.
  Akun beremail sama ditandai "Email sama dengan akun lain".
- **Export token**: tombol per akun + Export semua token di
  account manager, format JSON array `{email, refresh_token}`
  kompatibel Antigravity Tools lewat dialog simpan Windows,
  dengan konfirmasi dan peringatan keras: file plaintext berisi
  kredensial, jangan share/upload/kirim ke chat. Export selalu
  plaintext format Tools, tidak pernah terenkripsi/dpapi_b64.
  Bila refresh_token belum terparse, host mengekstraknya dari
  file token core lokal; bila tetap tidak ditemukan, export
  gagal dengan penjelasan jelas. Import format lama
  {email, dpapi_b64} tetap didukung, tapi blob itu hanya bisa
  dibuka user Windows yang sama. Nilai token tidak masuk log.
- **Migrasi profil lama**: token dari home terisolasi profil
  tambahan versi lama diimpor ke vault bila ada; folder profil
  lama tidak dihapus otomatis.
- **Hapus akun** = hapus vault + file token legacy-nya agar
  tidak bangkit bila slug dibuat ulang. Akun utama tidak bisa
  dihapus.

> **Peringatan keamanan jujur:** desain token-swap berarti host
> kini menyimpan salinan token tiap akun (terenkripsi DPAPI) atas
> permintaanmu, beda dari desain lama yang tidak menyentuh token.
> **Jangan share folder `tokens`** atau file `.bin` di dalamnya ke
> siapa pun. Siapa pun yang login sebagai user Windows kamu bisa
> mendekripsinya.

Cara pindah akun, pilih yang paling cepat:

1. **Ctrl+Shift+A** di dalam UI → account manager → klik akun tujuan.
2. Klik kanan ikon tray → **Ganti akun** → klik akun tujuan,
   langsung pindah tanpa membuka pemilih.
3. Saat start, bila ada lebih dari satu akun, account manager
   tampil duluan.

Kalau Chrome menampilkan `ERR_CONNECTION_REFUSED` di halaman
callback tapi AgyHost sudah sampai onboarding, klik **Continue** di
AgyHost — loginnya sudah diterima core. Bila masih di layar login,
salin URL `http://localhost:<port>/auth/callback?...` dari address
bar Chrome, tempel di panel Rustivity pojok kiri bawah layar
login (atau kolom **Tempel URL callback localhost** di account
manager / menu tray **Masukkan URL callback…**), lalu
**Kirim callback** — host
memvalidasi ketat host localhost/127.0.0.1 + path callback,
meneruskan ke listener core lokal lewat callback proxy persisten
10 menit (listener core mati = callback diantre terenkripsi di
memori dan diteruskan ke listener core terbaru), dan tidak
menyimpan URL/query ke disk atau mencatatnya ke log. Jangan pindah akun di
tengah login; AgyHost akan minta konfirmasi dulu sebelum mematikan
core profil yang belum selesai login.

## Fitur host

- **Title bar terpadu** — jendela frameless, menu
  Antigravity/Workspace/View/Window sebaris tombol
  minimize/maximize/close, tidak ada title bar putih dobel.
  Drag dari area kosong baris atas, double-click maximize, resize
  dari tepi, Aero Snap jalan, maximize tidak menutupi taskbar.
  Bermasalah di mesinmu? Matikan dari tray **Title bar terpadu**
  (berlaku sesudah restart) atau flag `--native-titlebar`.
- **System tray** — tutup jendela (X) = sembunyi ke tray, core
  tetap jalan; **Keluar** dari tray mematikan core bersih.
  Menu tray: Buka Antigravity, Ganti akun, Kelola akun, Buka folder
  data profil, Cek update, Pasang perintah antigravity, Buka log
  host, DevTools, Tutup ke tray, Title bar terpadu, Keluar.
- **Perintah `antigravity` di cmd** — menu tray **Pasang perintah
  antigravity** atau `AgyHost.exe --install-cli` memasang shim di
  `%LOCALAPPDATA%\AgyHost\bin\` + PATH user (tanpa admin). Sesudah
  itu di terminal baru cukup ketik `antigravity`. Catatan: perintah
  itu membuka AgyHost ini, bukan Antigravity resmi Google.
- **Self-update** — AgyHost mengecek GitHub Releases di background
  dan menampilkan banner bila ada versi baru. Klik **Update
  sekarang**: ZIP diunduh, SHA-256 diverifikasi terhadap digest API
  GitHub, exe diganti, AgyHost restart sendiri. Tidak pernah update
  otomatis tanpa klik. Pengguna v0.2.0 update manual sekali ke
  v0.2.1+ karena versi itu belum punya updater. Bila GitHub API
  gagal (mis. rate limit HTTP 403), cek update jatuh ke feed Atom
  lalu halaman HTML Releases; jalur fallback itu tidak punya
  digest, jadi banner mengarahkan download manual dari halaman
  Releases — install otomatis tetap wajib verifikasi SHA-256.
  Cek background yang gagal hanya masuk log, tidak ada dialog;
  dialog hasil hanya untuk cek manual tray/menu Rustivity.
- **Devlog** — tombol kecil **devlog** di pojok kanan bawah, atau
  **Ctrl+Shift+L**: panel log UI (console, error JS + stack,
  request gagal, cek root UI) dengan tombol Salin. Log host lengkap
  di `%LOCALAPPDATA%\AgyHost\logs\agy-host.log`, bisa dibuka dari
  tray **Buka log host**; DevTools WebView2 dari tray **DevTools**.
  Kalau layar hitam, devlog ini yang pertama dicek.
- **Storage persisten per profil** (v0.3.0) — `nativeStorage` UI
  disimpan host di `%LOCALAPPDATA%\AgyHost\storage\<slug>.json`,
  bukan localStorage WebView2 yang origin-bound ke port acak core
  (itu penyebab modal onboarding "One last thing…" muncul tiap
  buka di versi lama).
- **Zoom** (v0.3.1) — **Ctrl+** / **Ctrl+=** memperbesar,
  **Ctrl-** memperkecil, **Ctrl+0** kembali 100% (numpad Add/
  Subtract juga bisa). Langkah 10%, rentang 50%–200%, zoom
  WebView2 native, indikator persen tampil sebentar, levelnya
  tersimpan di `settings.json` dan diterapkan lagi saat buka /
  switch akun.
- **Single-instance** (v0.3.1) — membuka AgyHost kedua tidak
  menyalakan core kedua; jendela instance pertama difokuskan
  (termasuk dari tray) lalu instance kedua keluar.
- **Menu Rustivity** (v0.3.4) — label menu bar UI core jadi
  **Rustivity**, item versinya `Rustivity v<versi host> · Core
  <versi core>`, dan dropdown-nya berisi bagian **Fitur
  Rustivity** yang isinya hanya item yang bisa diklik dan
  beraksi: account manager (Ctrl+Shift+A), zoom in/out/reset
  (Ctrl++/Ctrl+-/Ctrl+0), devlog (Ctrl+Shift+L), toggle mode
  hemat RAM (berlaku sesudah restart), dan cek update.
  **Check for Updates** di menu
  itu mengecek update AgyHost dari GitHub Releases. Patch-nya
  hanya menu bar + dropdown, kata Antigravity di conversation/
  settings/terms tidak diubah.

## Peringatan: cek versi core (bug SSD)

Core Antigravity versi lama punya bug fatal: task log command
background di-rewrite penuh kira-kira tiap detik, bukan append.
Log 25 MB pernah tercatat menulis 287 GB ke SSD dalam ±3,5 jam
(issue `google-antigravity/antigravity-cli#1641`).

Fix diklaim masuk di **Antigravity App 2.40.1+ / CLI 1.5.31+**.
AgyHost membaca versi dari FileVersionInfo `Antigravity.exe` dan
menampilkan peringatan keras bila terdeteksi di bawah 2.40.1.
**Update Antigravity resmi dulu** sebelum memakai host ini untuk
command background panjang (dev server, watcher, test runner).
Update core tetap lewat installer resmi Google; sesudahnya AgyHost
otomatis memakai core baru.

## Keterbatasan & yang belum terverifikasi

Jujur saja, ini project muda. Sudah terbukti di mesin pengembang:
UI core kebuka penuh, login akun utama kebawa, account manager +
switch akun, login akun kedua sampai onboarding, title bar terpadu,
tray, devlog.

Belum terverifikasi end-to-end, anggap eksperimental:

- **Auto-provision core** di mesin yang benar-benar belum punya
  Antigravity (unduh → verifikasi Authenticode → install silent).
  Ada fallback buka halaman download resmi bila mentok.
- **Plugin** dari UI core: diurus core/Google dan harusnya jalan,
  tapi belum dites. Plugin yang butuh host Electron khusus
  (computer-use/actuator) kemungkinan gagal.
- **Voice/mic**: izin diteruskan ke WebView2/Windows, fitur
  voice-nya belum dites.
- **Computer-use / browser agent / sidecars**: flag diteruskan
  seperti host resmi, perilakunya di host ini belum dites.
  Browser internal Antigravity (tab web di dalam UI) di app resmi
  adalah WebContentsView guest Electron (`wcvBrowser`) +
  actuator sidecar; host Rust/WebView2 tidak punya guest itu,
  jadi tab browser internal **tidak bisa menampilkan halaman**
  di AgyHost (dulu hitam hang; sejak v0.3.1 bridge-nya menolak
  jujur `SIDECAR_MISSING` supaya pane menampilkan error, dan
  navigasi URL dibuka di browser default). Computer preview
  (`agyComputerPreview`) sama: belum didukung, error jujur,
  bukan layar hitam. Situs seperti google.com juga menolak
  di-iframe (`X-Frame-Options`), jadi tidak ada jalur iframe
  aman untuk menampilkannya di dalam UI.
- **Self-update** end-to-end di Windows asli.
- **RAM total** (angka jujur screenshot Yoga, 22 Des 2026):
  dialog lama kami yang menjumlah **working set mentah** pernah
  menampilkan total **910,9 MB** (host 22,4 MB, core+sidecar
  5 proses 363,2 MB, WebView2 8 proses 525,4 MB) — angka itu
  menghitung halaman shared dobel-dobel dan **tidak adil**
  dibanding total grup Antigravity resmi 746,1 MB. Sejak v0.3.7
  menu tray **Lihat pemakaian RAM** menampilkan **private
  working set** (kolom Memory Task Manager) + private bytes +
  proses terbesar; itulah angka yang boleh dibandingkan. Screenshot
  Task Manager lain di hari yang sama: WebView2 358,3 MB
  (renderer 226,6 MB, GPU 87,8 MB), host ~3,5 MB, core ~192 MB.
  Core Google dan renderer UI tetap makan RAM besar, bukan sulap;
  klaim total final menunggu pengukuran private working set di
  mesinmu. **Mode hemat RAM (eksperimental)** hanya mengecilkan
  heap JS + cache dan **tidak mematikan GPU**: di LOQ Yoga
  `--disable-gpu`/software rendering terbukti menaikkan RAM
  sampai ~1 GB, jadi mode ini tidak menjanjikan turun — ukur
  sendiri, matikan lagi dari tray/menu Rustivity bila tidak
  membantu (berlaku sesudah restart).
- **Sertifikat loopback**: bila core melayani HTTPS self-signed,
  WebView2 perlu `--ignore-certificate-errors` karena wry belum bisa
  allowlist sertifikat khusus `127.0.0.1`. Navigasi top-level
  dikunci ke origin core dan link eksternal/OAuth dilempar ke
  browser default yang memverifikasi sertifikat normal, tapi
  subresource https di dalam UI ikut tidak diverifikasi. Ini
  kompromi yang disadari, bukan fitur.

Jangan jalankan AgyHost dan Antigravity resmi bersamaan dengan
akun utama yang sama sebelum jelas aman: dua core bisa berebut
data/token yang sama.

## Troubleshooting

### Modal "One last thing…" muncul tiap buka

Flag onboarding selesai disimpan UI. Sejak v0.3.0 `nativeStorage`
persisten di host per profil (`%LOCALAPPDATA%\AgyHost\storage\<slug>.json`),
dan sejak v0.3.2 semua kunci `localStorage` UI juga dimirror ke
storage host lalu di-restore sebelum UI jalan — karena origin UI
`127.0.0.1:<port acak>` berubah tiap core nyala, localStorage
bawaan WebView2 tidak awet antar-buka. Klik **Continue** sekali di
v0.3.2, tutup/buka lagi: modal tidak boleh muncul. Masih muncul?
Klik tombol **devlog** pojok kanan bawah dan cari baris
`nativeStorage getItems`, `updateItems kunci`, dan
`localStorage-mirror` — baris itu menunjukkan kunci apa yang
ditulis UI dan apakah snapshot host terbaca.

### "This conversation is also open in another app"

Banner itu dari core: conversation yang sama sedang terbuka di
app lain dengan data yang sama. Penyebab tersering: Antigravity
resmi masih jalan (termasuk sembunyi di tray) bersamaan dengan
AgyHost Akun utama, atau AgyHost dibuka dua kali di versi lama.
Sejak v0.3.1 AgyHost single-instance dan menampilkan peringatan
kuning bila mendeteksi proses `Antigravity.exe` /
`language_server*.exe` asing saat Akun utama aktif — tapi host
**tidak membunuh proses apa pun tanpa izinmu**. Solusinya: tutup
Antigravity resmi / instance lain itu (cek tray dan Task Manager),
lalu pakai satu app saja untuk akun utama. Mengirim pesan dari
dua app sekaligus bisa membuat conversation konflik.

### Projects / workspace hilang sesudah update

Folder data resmi Antigravity (`%USERPROFILE%\.gemini\antigravity`
untuk Akun utama) **tidak disentuh AgyHost** — conversation dan
data core tetap di sana, update host tidak menghapusnya. Yang bisa
hilang adalah state tampilan UI (daftar project/workspace) yang
disimpan di storage host per profil
(`%LOCALAPPDATA%\AgyHost\storage\<slug>.json` +
`<slug>.sync.json`). Sejak v0.3.5 storage itu anti-wipe: hasil
merge kosong tidak pernah menimpa file berisi, merge besar/file
rusak dibackup dulu ke `<file>.bak`, snapshot file rusak jatuh ke
backup, dan `localStorage.clear()` UI tidak memirror hapus kunci
project/workspace.

Kalau project tetap tidak tampil: (1) pastikan kamu masuk profil
yang benar (Ctrl+Shift+A — Akun utama datanya sama dengan app
resmi); (2) buka lagi folder workspace-nya dari UI (Open
Workspace / tambah project), conversation lama di folder data
resmi harusnya kebaca lagi; (3) cek devlog baris
`nativeStorage snapshot host siap` (jumlah kunci) dan log host
baris `storage ... total N kunci` — kalau totalnya 0 padahal
sebelumnya ada isi, file `.bak` di folder storage bisa
dikembalikan manual (tutup AgyHost, salin `<slug>.json.bak`
menjadi `<slug>.json`).

## Opsi command line

```
AgyHost.exe --core "C:\path\ke\language_server.exe"   # override lokasi core
            --ide-version 2.42.1                      # override versi Antigravity
            --app-data-dir antigravity                # folder data core (default)
            --port-timeout 60                         # detik tunggu port core
            --profile akun-ke-2                       # langsung start profil ini
            --list-profiles                           # cetak daftar profil + status login
            --check-update                            # cek versi terbaru lalu keluar
            --install-cli                             # pasang perintah antigravity/agyhost
            --devtools                                # devtools WebView2
            --native-titlebar                         # title bar Windows bawaan
```

Environment variable `AGY_CORE_PATH` juga diterima sebagai
pengganti `--core`.

Data host ada di `%LOCALAPPDATA%\AgyHost\`: `logs\` (log host),
`profiles.json` (metadata akun: nama, slug, waktu — bukan token),
`profiles\<slug>\home` (home akun tambahan), `storage\` (storage UI
per profil), `webview2\` (profil WebView2), `settings.json`,
`bin\` (shim perintah cmd).

## Build dari source

Butuh Rust stable. Di Windows:

```
cargo test --release
cargo build --release
```

Hasilnya `target\release\AgyHost.exe`. CI GitHub Actions
(`.github/workflows/build-windows.yml`) menjalankan test + build di
`windows-latest` lalu membungkus `AgyHost.exe` + README + CHANGELOG
jadi `AgyHost-windows-portable.zip` — ZIP yang sama dengan yang ada
di Releases. Dependensi sengaja minimal: `wry`, `tao`, `getrandom`,
`windows-sys` (khusus Windows); versi wry/tao di-pin karena API-nya
sering berubah antar-minor.

Struktur singkat:

```
src/main.rs     jendela tao + WebView2, state profil, navigasi terkunci
src/core.rs     locate/spawn core, parse port, probe skema, cek versi
src/profile.rs  profil akun, isolasi home, status login metadata
src/storage.rs  nativeStorage persisten per profil (JSON host)
src/provision.rs unduh + verifikasi + install core resmi first-run
src/shim.rs     shim JS bridge bentuk preload resmi + devlog + titlebar
src/splash.rs   splash, account manager, provision, error, banner
src/update.rs   self-update GitHub Releases (verifikasi SHA-256)
src/tray.rs     system tray Win32
src/cli.rs      shim perintah antigravity/agyhost + PATH user
src/win.rs      job object anti-orphan, FileVersionInfo, ShellExecute
src/log.rs      log file host
```

## Lisensi & logo

Kode AgyHost berlisensi [MIT](LICENSE). Logo A gradien di ikon
adalah kiriman pemilik repo di atas latar merah api; Antigravity
dan logo resminya adalah milik Google. Project ini tidak
berafiliasi dengan Google.

## Discord Rich Presence

Toggle dari tray **Discord Rich Presence** atau menu Rustivity.
Default memakai Discord app **Rustivity** milik pemilik repo
(Application ID publik `1584924108565782740`, app icon logo A
api); bisa di-override lewat `discord_client_id` di settings.json
AgyHost atau env `AGY_DISCORD_CLIENT_ID`.

Supaya gambar activity muncul, pemilik app harus upload Rich
Presence art asset bernama **`rustivity`** di Discord Developer
Portal, app Rustivity, Rich Presence, Art Assets (logo A api,
minimal 512x512).

Activity: details = nama project/workspace aktif saja dari
breadcrumb header (bukan nama conversation/chat; fallback
"Workspace"), state = model aktif persis label model picker di
area input bawah (fallback profil + versi), tombol
**Get Rustivity** ke repo ini, waktu mulai. Nama profil saja,
tanpa email/isi conversation. Discord mati tidak memblokir UI;
koneksi IPC lokal dicoba ulang dengan backoff.


### Akun baru masih terbaca login akun lama

Klik **Bersihkan sesi & login ulang** di account manager. Yang
dibersihkan hanya token/auth/session: file token kandidat di
`~/.gemini`, file sesi/state auth di `~/.gemini` + AppData
Antigravity, kunci auth di storage UI (`app_storage.json` +
nativeStorage host), dan target Credential Manager
antigravity/jetski/gemini. Folder brain/projects/conversations/
workspace/settings/chat **tidak disentuh**; file yang dibersihkan
dibackup ke `%LOCALAPPDATA%\AgyHost\session-backup\<epoch>` dan
nama file-nya tercatat di log host. Vault token akun lama aman.


## Tambah akun & switch account (v0.4.12 test)

**Tambah akun manual** di account manager (Ctrl+Shift+A):
deep-clear SEMUA store kredensial/sesi (file token, Credential
Manager legacy+unified, kunci auth `state.vscdb`, onboarding
`app_storage.json`, storage/sesi) dengan backup, verifikasi
identitas kosong sebelum spawn, wajib layar Welcome + email kartu
kosong, lalu login resmi core. Email hasil login wajib beda dari
akun sebelumnya dan tidak duplikat kartu lain; kalau sama, proses
berhenti dan sesi akun sebelumnya di-rollback. Sesudah login sah,
email terikat ke kartu profil itu dan token tersimpan ke vault
DPAPI. Log host berisi diagnostik fingerprint email per store
(bukan email/token utuh) buat membuktikan urutannya.

**Tambah akun Google (auto OAuth)**: klik tombolnya, browser
Google dibuka, callback localhost diterima listener host otomatis
(hidup 10 menit, countdown di account manager), code ditukar,
email diambil dari userinfo, kartu/profil + vault dibuat otomatis,
lalu langsung switch token — tidak perlu tempel callback manual.
Client secret **tidak di-hardcode** di repo publik: runtime dari
`google_client_secret` settings.json/env kamu, atau dibaca dari
instalasi resmi Antigravity milikmu sendiri di mesinmu (hanya di
memori, tidak disimpan/dicatat). Risiko jujur: consent screen
bilang Antigravity tapi penerima token Rustivity
(impersonation client Antigravity), risiko anti-abuse/ToS
sedang-tinggi; ada konfirmasi sebelum sesi dimulai. Jalur lebih
aman tetap tambah akun manual/import JSON.

**Callback proxy login core**: bila Chrome callback
`ERR_CONNECTION_REFUSED` sesudah refresh/restart core, host tetap
menerima callback manual/refresh Chrome selama sesi login
10 menit, mengantre terenkripsi di memori, dan meneruskan ke
listener core terbaru. Kartu akun persisten: profiles.json
merge/backup/verifikasi + rekonsiliasi dari vault, kartu manual
tidak hilang sesudah refresh/restart host.

Switch akun = access segar dipakai langsung, access kedaluwarsa
ditulis wrapper expiry lampau dan core resmi me-renew sendiri,
core dimatikan, semua store kredensial ditulis format benar
dengan backup, core spawn sekali, email UI diverifikasi;
project/conversation tetap sama. Import/export JSON email +
refresh_token tetap tersedia.
