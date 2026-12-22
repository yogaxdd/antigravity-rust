# antigravity-rust (AgyHost)

Host Rust ringan pengganti Electron untuk Antigravity di Windows.
Repo tujuan: `yogaxdd/antigravity-rust`.

Antigravity resmi itu dua lapis: host Electron + core `language_server.exe`
(binary Go tertutup milik Google). Project ini membuang lapis Electron-nya
saja dan menggantinya dengan host Rust kecil (wry/tao + WebView2 bawaan
Windows). Core agent, model, login Google, dan kuota tetap punya Google
sepenuhnya.

**ZIP ini tidak berisi `language_server` Google.** Binary itu tertutup
milik Google; membundel/redistribusinya tidak benar dan cepat basi.
Sebagai gantinya AgyHost **auto-provision core saat first-run**: bila
core belum ada, splash menawarkan tombol **Download core resmi** —
host mengunduh installer Windows x64 resmi langsung dari
antigravity.google atas klik kamu, memverifikasi tanda tangan
Authenticode **Google LLC** sebelum menjalankan apa pun, lalu
menginstallnya silent per-user dan langsung jalan sendiri. Di PC yang
sudah ada Antigravity resmi, core otomatis ketemu dan rasanya full
pack. App Electron resmi boleh tetap ada di disk, tapi tidak pernah
dijalankan AgyHost.

Status: **v0.3.0** (nativeStorage persisten di host per profil — fix onboarding "One last thing…" muncul tiap buka karena localStorage origin-bound ke port acak core; v0.2.9 account manager satu klik ala Antigravity-Manager secara UX tanpa mengambil alih token: kartu akun + status login metadata, submenu tray Ganti akun, splash pindah akun, log auth diredaksi; v0.2.8 fix isolasi profil; v0.2.7 fix pemilih akun tidak bisa diklik: script halaman inline di-namespace `window.__agyHostPage`, tidak lagi bentrok `ipc` dengan shim/wry; v0.2.6 title bar terpadu frameless sebaris menu bar UI core; v0.2.5 logo A kiriman pemilik repo di atas latar merah api untuk ikon exe/jendela/tray + splash/pemilih akun/error; v0.2.4 overlay devlog buat diagnosis layar hitam; v0.2.3 fix UI hitam polos: csrfToken shim memakai csrf per-spawn; sebelumnya v0.2.2 fix black screen "unauthorized": host memilih
port HTTPS UI core, bukan port HTTP RPC; v0.2.1: self-update dari
GitHub Releases + system tray + perintah `antigravity` dari cmd;
v0.2: fast switch account + auto-provision core).
Tes LOQ v0.2.1 (22 Des 2026): jendela hitam dengan teks
`unauthorized` — host salah memilih port HTTP RPC core (root-nya
memang membalas unauthorized), padahal UI dilayani port HTTPS core.
v0.2.2 mengumpulkan semua kandidat port dari output/log core,
mengklasifikasikannya (petunjuk log + probe skema), dan memilih port
HTTPS untuk UI; port HTTP hanya fallback terakhir. Splash gelap
bergaya Antigravity tampil selama core menyala. UI core kebuka penuh setelah probe, login profil baru,
switch saat jalan, auto-provision, self-update, dan tray
**belum terverifikasi** di LOQ;
lihat daftar di bawah.

## Kenapa

Antigravity resmi bisa makan 1–2 GB RAM hanya saat dibuka di laptop
RAM 12 GB. Sebagian dari itu Electron. Host Rust ini targetnya memotong
bagian host-nya; core Go Google tetap makan RAM-nya sendiri, jadi totalnya
**tidak dijanjikan** sebelum diukur (cara ukur di bawah).

## Cara build (GitHub Actions)

1. Push repo ini ke GitHub (`yogaxdd/antigravity-rust`).
2. Workflow `.github/workflows/build-windows.yml` jalan otomatis di
   `windows-latest`: `cargo test --release`, `cargo build --release`,
   lalu membungkus full pack `AgyHost.exe` + README + CHANGELOG jadi
   `AgyHost-windows-portable.zip` (tetap tanpa binary Google).
3. Download artifact `AgyHost-windows-portable` dari tab Actions.

Build lokal di Windows juga bisa kalau ada Rust stable:
`cargo build --release`, hasilnya `target\release\AgyHost.exe`.

## Cara jalan di LOQ

Syarat: Windows 11 (WebView2 sudah bawaan). Antigravity resmi **tidak
perlu** diinstall manual dulu — lihat auto-provision di bawah.

1. Ekstrak ZIP portable, jalankan `AgyHost.exe`.
2. AgyHost mencari core di:
   - `%LOCALAPPDATA%\Programs\Antigravity\resources\bin\language_server.exe`
     (layout baru), atau
   - `...\resources\app\extensions\antigravity\bin\language_server_windows_x64.exe`
     (layout lama).
3. **Core belum ada?** Splash first-run menampilkan tombol
   **Download core resmi**. Klik = host mencari URL installer Windows
   x64 resmi (parse halaman https://antigravity.google/download,
   fallback feed rilis hub Google; URL divalidasi ketat ke bucket
   `storage.googleapis.com/antigravity-public/antigravity-hub/...`),
   mengunduhnya dengan progres % di splash memakai `curl.exe` bawaan
   Windows, memverifikasi Authenticode harus **Valid + signer
   O=Google LLC** (gagal = file dihapus, tidak ada yang dijalankan),
   lalu menjalankan installer NSIS silent per-user (`/S`), menghapus
   installer sementara, dan lanjut spawn core seperti biasa. Unduhan
   hanya atas klik kamu, tidak pernah otomatis diam-diam. Ada juga
   tombol buka halaman download resmi + Coba lagi sebagai fallback
   manual. Installer sementara disimpan di
   `%LOCALAPPDATA%\AgyHost\downloads\` dan dihapus setelah selesai.
4. Jendela "Antigravity" langsung terbuka dengan splash gradien merah api inline
   (logo A kiriman pemilik repo, status Bahasa Indonesia). Core di-spawn
   di background dengan flag yang sama seperti host Electron resmi
   (`--standalone`, `--https_server_port 0`, `--csrf_token <uuid>`,
   `--app_data_dir antigravity`, `--enable_sidecars`, dll), port loopback
   dibaca dari output core / log
   `%APPDATA%\Antigravity\logs\language_server.log`, lalu skema UI
   di-probe (GET HTTP polos tanpa csrf: respons `HTTP/...` = plain HTTP,
   byte non-HTTP/koneksi ditutup = HTTPS) dan WebView2 dinavigasi ke
   origin hasil probe. Hasil probe tercatat di log host.
5. Core gagal/timeout/mati di tengah jalan = halaman error inline gaya
   sama (pesan + lokasi log + tombol Coba lagi), bukan dialog polos.
6. Tutup jendela = core dimatikan (kill manual + Windows job object
   `KILL_ON_JOB_CLOSE`, jadi host crash pun core tidak jadi orphan).

Opsi command line:

```
AgyHost.exe --core "C:\path\ke\language_server.exe"   # override lokasi core
            --ide-version 2.42.1                      # override versi Antigravity
            --app-data-dir antigravity                # folder data core (default)
            --port-timeout 60                         # detik tunggu port core
            --profile akun-kedua                      # langsung start profil ini
            --list-profiles                           # cetak daftar profil
            --devtools                                # devtools WebView2
            --native-titlebar                         # title bar Windows bawaan
```

Environment variable `AGY_CORE_PATH` juga diterima sebagai pengganti
`--core`.

Log host ada di `%LOCALAPPDATA%\AgyHost\logs\agy-host.log` (termasuk
output core dan error UI). Profil WebView2 di
`%LOCALAPPDATA%\AgyHost\webview2`. Karena binary GUI tidak punya konsol,
error fatal ditampilkan sebagai dialog + ditulis ke log.

Jangan jalankan AgyHost dan Antigravity resmi bersamaan dengan
profil default yang sama sebelum jelas aman: dua core bisa berebut
data/token yang sama.

## Fast switch account (v0.2)

- **Akun utama** (default): perilaku lama persis. Home asli,
  `--app_data_dir antigravity`, login + percakapan Antigravity resmi
  langsung kebawa, tidak login ulang.
- **Akun tambahan**: tiap profil punya home sendiri di
  `%LOCALAPPDATA%\AgyHost\profiles\<slug>\home`. Core di-spawn dengan
  env `HOME`, `USERPROFILE`, `HOMEDRIVE`+`HOMEPATH`, `APPDATA`,
  `LOCALAPPDATA`, dan `TEMP`/`TMP` semuanya menunjuk ke home profil
  (core Windows bisa membaca known folders/env lain selain
  USERPROFILE), plus `--app_data_dir antigravity-<slug>` (Akun utama
  tetap `antigravity`), jadi state dan token core terisolasi per
  profil walau resolusi home core mengabaikan env. Core lama
  dimatikan dan ditunggu exit-nya (maks 5 detik, pid tercatat di log)
  sebelum core profil berikutnya spawn. Log host mencatat profil,
  app_data_dir, dan env isolasi tiap spawn (tanpa token).
  Catatan storage (v0.3.0): `nativeStorage` UI dan storage sinkron
  shim persisten di host per profil di
  `%LOCALAPPDATA%\AgyHost\storage\<slug>.json` (+ `<slug>.sync.json`),
  bukan localStorage WebView2. Dulu localStorage origin-bound ke
  `http://127.0.0.1:<port acak>` core yang berubah tiap spawn, jadi
  flag onboarding selesai hilang dan modal "One last thing…"
  muncul tiap buka. Host menyuntikkan snapshot saat spawn profil,
  `updateItems` merge atomik (tmp+rename, null = hapus), migrasi
  sekali dari localStorage lama bila file host masih kosong. Isi
  item tidak pernah dicatat ke log (kunci saja). Folder data resmi
  Antigravity tidak disentuh.
  Token login sendiri disimpan core di home profil, bukan WebView2. Host tidak pernah membaca/menyalin/mencatat isi token; yang
  disimpan host hanya metadata di
  `%LOCALAPPDATA%\AgyHost\profiles.json` (nama, slug, waktu).
- Akun baru **mulai dari nol**: login sekali di profil itu, sesudahnya
  token tersimpan oleh core di home profilnya, jadi pindah akun tidak
  perlu login ulang. Percakapan dan setting tiap profil terpisah.
- Cara ganti (v0.2.9, flow account manager satu klik): bila ada
  lebih dari satu profil, splash menampilkan **account manager**
  saat start — kartu tiap akun dengan badge **Aktif**/**Terakhir
  dipakai**, status **Sudah login**/**Belum login** (dideteksi hanya
  dari keberadaan+ukuran file token core; isi token tidak pernah
  dibaca host), dan tombol **Masuk**/**Switch**. Klik akun = core
  lama dimatikan + ditunggu exit, splash "Pindah ke <nama>…", core
  profil tujuan spawn, UI refresh otomatis, tanpa restart exe dan
  tanpa login ulang untuk akun yang sudah login. Di dalam UI core
  tekan **Ctrl+Shift+A** untuk membuka account manager, atau klik
  kanan tray → submenu **Ganti akun** → klik akun tujuan untuk
  switch langsung tanpa membuka pemilih (**Kelola akun…** membuka
  account manager). Tambah akun dari account manager (isi nama,
  Enter) langsung masuk layar login core; hapus akun tambahan
  dengan konfirmasi (menghapus token+data profil itu permanen;
  Akun utama tidak bisa dihapus).
- **Beda dari Antigravity-Manager** (lbjlaq): Manager OAuth sendiri,
  menyimpan refresh token semua akun, lalu switch dengan menyuntikkan
  kredensial ke client resmi + restart app resminya. AgyHost meniru
  UX-nya saja (daftar akun, satu klik, app refresh): token tetap
  milik core per profil, host tidak menyimpan refresh token, tidak
  membaca isi token, dan tidak menyuntikkan kredensial ke mana pun.
  Konsekuensinya tidak ada dashboard kuota/rotasi otomatis — itu
  butuh memegang token.
- **Login akun baru & callback localhost**: login Google dibuka di
  Chrome/browser default (normal, sama seperti app resmi), Google
  mengembalikan ke `localhost:<port>/auth/callback` milik **core
  yang sedang jalan**. Bila Chrome menampilkan
  `ERR_CONNECTION_REFUSED` di callback tapi AgyHost sudah sampai
  onboarding, klik **Continue** di AgyHost — loginnya sudah diterima
  core. Jangan tutup/pindah akun selama login berlangsung: AgyHost
  meminta konfirmasi sebelum mematikan core profil yang belum login.
  URL yang diminta core dibuka host (`ANTIGRAVITY_OPEN_URL:` di
  stdout core, pola host resmi) dibuka di browser default, dan
  baris log auth selalu diredaksi (query/state/code tidak masuk
  log host).
- CLI: `--profile <slug>` langsung start profil tertentu,
  `--list-profiles` mencetak daftar profil.

## Self-update dari GitHub Releases (v0.2.1)

AgyHost mengecek rilis baru di
[github.com/yogaxdd/antigravity-rust/releases](https://github.com/yogaxdd/antigravity-rust/releases)
di background saat splash/pemilih akun tampil (list releases, karena
rilis kita prerelease). Cek gagal (offline/rate limit) cuma dicatat di
log dan tidak mengganggu UI. Bila ada versi lebih baru, banner kecil
muncul: **Update sekarang** / **Nanti**.

Klik Update sekarang = ZIP portable diunduh dari GitHub (progres % di
banner), **SHA-256-nya diverifikasi terhadap digest dari API GitHub**
(digest hilang/tidak cocok = berhenti, file dihapus, tidak ada yang
dipasang), diekstrak pakai PowerShell `Expand-Archive` bawaan Windows,
exe lama di-rename jadi `AgyHost.exe.old`, exe baru dipasang dengan
nama yang sama, core dimatikan bersih, lalu AgyHost restart sendiri ke
versi baru. File `.old` dibersihkan saat start berikutnya. Folder exe
tidak bisa ditulis = error jelas + tombol buka halaman Releases untuk
update manual. Update **tidak pernah** jalan otomatis tanpa klik.

Catatan: pengguna **v0.2.0 harus update manual sekali** ke v0.2.1
(download ZIP dari Releases, timpa exe lama), karena v0.2.0 belum punya
updater. Sesudah itu update berikutnya lewat banner. Cek manual:
`AgyHost.exe --check-update` atau menu tray **Cek update**. Ini update
host AgyHost saja; update core Antigravity tetap lewat installer resmi
Google (sesudahnya AgyHost otomatis memakai core baru).

## System tray (v0.2.1)

Ikon AgyHost di system tray Windows. Klik kiri/double-click =
tampilkan jendela. Klik kanan = menu: **Buka Antigravity**, submenu
**Ganti akun** (daftar akun + status login, klik = switch satu klik;
**Kelola akun…** membuka account manager), **Buka folder data profil**
(folder `.gemini` profil aktif di Explorer), **Cek update**, **Pasang
perintah antigravity**, **Buka log host**, **DevTools**, centang
**Tutup ke tray**, centang **Title bar terpadu**, **Keluar**.

Tutup jendela (X) = **sembunyi ke tray, core tetap jalan** (agent di
background tidak mati). **Keluar** dari tray = core dimatikan bersih
lalu proses keluar, ikon tray hilang. Perilaku tutup-ke-tray bisa
dimatikan dari centang menu itu; pilihan tersimpan di
`%LOCALAPPDATA%\AgyHost\settings.json` (default ON).

## Title bar terpadu (v0.2.6)

Jendela frameless: tidak ada title bar Windows putih dobel di atas
menu bar UI core. Menu **Antigravity / Workspace / View / Window**
tetap di kiri, tombol minimize/maximize/close overlay di kanan atas
sebaris menu (hover close merah, ikon maximize berubah jadi restore
saat maximized). Area kosong baris atas bisa di-drag untuk memindah
jendela, double-click area itu maximize/restore, tepi jendela 6px
bisa di-drag untuk resize. Maximize dibatasi work area monitor
(tidak menutupi taskbar) dan Aero Snap dipertahankan. Splash,
pemilih akun, dan halaman error memakai tombol jendela yang sama di
atas tema merah api. Bila frameless bermasalah di mesinmu, matikan
dari menu tray **Title bar terpadu** (berlaku sesudah restart) atau
jalankan dengan `--native-titlebar`.

## Perintah `antigravity` dari cmd (v0.2.1)

Menu tray **Pasang perintah antigravity** atau
`AgyHost.exe --install-cli` memasang shim
`%LOCALAPPDATA%\AgyHost\bin\antigravity.cmd` (+ alias `agyhost.cmd`)
yang meneruskan semua arg ke exe AgyHost saat ini, dan menambahkan
folder bin itu ke **PATH user** (registry HKCU, tanpa admin,
idempotent). Sesudah itu, di terminal **baru**:

```
antigravity
antigravity --profile <slug>
antigravity --check-update
```

Catatan: perintah `antigravity` ini membuka **AgyHost kita** (host
Rust), bukan Antigravity resmi Google. Bila PATH sudah punya
`antigravity` lain, pemasangan melaporkan lokasinya tapi shim tetap
dipasang; mana yang menang tergantung urutan PATH. Kalau exe AgyHost
dipindah folder, jalankan `--install-cli` sekali lagi dari lokasi baru.

## Plugin

Plugin resmi Antigravity diurus **core/UI Google**, bukan host ini, jadi
AgyHost tidak punya marketplace/installer plugin sendiri. Plugin yang
dipasang lewat UI core harusnya jalan seperti biasa karena core dan
folder datanya sama dengan Antigravity resmi: plugin di **Akun utama
kebawa**, sedangkan profil tambahan terpisah (pluginnya sendiri di
home profil itu; lihat menu tray **Buka folder data profil**). Ini
**belum terverifikasi di LOQ**. Plugin yang butuh kemampuan host
Electron khusus (mis. computer-use/actuator) mungkin gagal di host
Rust ini.

## Peringatan bug SSD — cek versi core dulu

Core Antigravity versi lama punya bug fatal: output command background
(task log) di-rewrite penuh kira-kira tiap detik, bukan append. Log
25 MB pernah tercatat menulis 287 GB ke SSD dalam ±3,5 jam
(issue `google-antigravity/antigravity-cli#1641`).

Fix diklaim masuk di **App 2.40.1+ / CLI 1.5.31+** (14–15 Des 2026).
AgyHost membaca versi dari FileVersionInfo `Antigravity.exe` dan
menampilkan peringatan keras bila terdeteksi di bawah 2.40.1. Deteksi
ini tidak 100% andal (metadata exe bisa tidak sama dengan versi core);
bila ragu, cek versi di Antigravity resmi dan pakai `--ide-version`.
**Update Antigravity resmi dulu** sebelum memakai host ini untuk command
background panjang (dev server, watcher, test runner).

## Risiko sertifikat loopback

Skema UI core tidak diasumsikan lagi sejak v0.1.1: host mem-probe port
loopback core sebelum navigasi. Tes LOQ pertama membuktikan core bisa
melayani plain HTTP (v0.1 yang memaksa https kena
`ERR_SSL_PROTOCOL_ERROR`). Bila core versi lain melayani HTTPS
self-signed, WebView2 menolaknya secara default dan wry tidak
mengekspos event `ServerCertificateErrorDetected` untuk mengizinkan
hanya origin `127.0.0.1`.

Argumen browser `--ignore-certificate-errors` **dipertahankan** di
v0.1.1 dengan alasan: argumen WebView2 harus ditentukan saat WebView
dibuat, padahal splash harus tampil sebelum core spawn dan skema baru
diketahui setelah probe. Bila hasil probe HTTP, argumen ini tidak
berpengaruh ke UI utama (tidak ada TLS ke loopback) dan hanya
menyentuh subresource https di dalam UI; bila HTTPS, argumen ini yang
membuat UI bisa dibuka sama sekali.

Mitigasi yang sudah dipasang:

- Navigasi top-level dikunci ke origin core hasil probe
  (`http(s)://127.0.0.1:<port core>`) saja; loopback skema salah
  diblokir di tempat.
- Link eksternal (termasuk OAuth Google) dibuka di browser default,
  yang memverifikasi sertifikat secara normal.
- `window.open` ke origin lain juga dilempar ke browser default.

Sisa risiko yang harus disadari: subresource `https://` dari origin lain
yang dimuat di dalam UI core (kalau ada) juga tidak diverifikasi
sertifikatnya di dalam WebView ini. Perbaikan yang benar (allowlist
sertifikat khusus loopback lewat API WebView2 langsung) masuk daftar
kerja berikutnya.

## Cara ukur RAM (host vs core vs WebView2)

Jangan percaya klaim ringan sebelum angka ini ada. Di LOQ:

1. Tutup Antigravity resmi dan AgyHost. Catat RAM bebas.
2. Buka AgyHost, tunggu UI siap, diamkan 1 menit tanpa prompt.
3. Buka Task Manager → tab **Details**, urutkan by Memory, catat:
   - `AgyHost.exe` (host Rust),
   - `language_server.exe` (core Google),
   - semua `msedgewebview2.exe` milik AgyHost (UI).
   Jumlahkan ketiganya = total AgyHost.
4. Tutup AgyHost, pastikan `language_server.exe` ikut hilang dari
   Task Manager (tes orphan).
5. Ulangi dengan Antigravity resmi: catat `Antigravity.exe` (semua
   prosesnya) + `language_server.exe`. Bandingkan totalnya pada kondisi
   yang sama (workspace sama, tanpa prompt berjalan).

Ukur juga setelah satu sesi agent nyata, bukan cuma idle — core bisa
tumbuh saat indexing/tool berjalan.

## Devlog (diagnosis layar hitam)

Tombol **devlog** kecil di pojok kanan bawah selalu tampil, di splash
maupun UI core. Klik atau tekan **Ctrl+Shift+L** buat membuka panel
log terakhir (maks 200 baris, bisa di-scroll, ada tombol **Salin**
buat ditempel ke chat/laporan). Isinya: console UI semua level,
error JS (`onerror` + stack), promise rejection, fetch/XHR yang
gagal atau non-2xx (method + path + status saja, tanpa query/header/
token), ringkasan config shim tanpa csrf, dan cek 5 detik apakah
body UI terisi — itu yang membedakan UI crash vs RPC ditolak core.
Semua baris devlog juga masuk log host
(`%LOCALAPPDATA%\AgyHost\logs\agy-host.log`), yang bisa dibuka dari
menu tray **Buka log host**. DevTools WebView2 bisa dibuka dari menu
tray **DevTools** atau flag `--devtools`.

## Belum terverifikasi (v0.2.7)

Sudah terbukti dari tes LOQ: jendela terbuka, core spawn, dan port
HTTP RPC core membalas `unauthorized` di root (v0.2.1 black screen).
Sisanya baru terbukti setelah tes v0.2.7 di LOQ:

- **Title bar terpadu**: drag dari area kosong menu bar, double-click
  maximize/restore, resize tepi, Aero Snap, dan maximize tidak
  menutupi taskbar belum terverifikasi di Windows asli.

- **Auto-provision core**: resolusi URL dari halaman download/feed,
  unduhan + progres, verifikasi Authenticode Google LLC, dan install
  silent `/S` belum pernah dijalankan end-to-end di mesin tanpa core.
  Bila salah satu tahap mentok, splash menyediakan fallback buka
  halaman download resmi + Coba lagi.
- **Fast switch account**: login profil baru (OAuth callback ke core
  dengan home profil), Ctrl+Shift+A saat UI jalan, dan isolasi token
  antar-profil belum terverifikasi di LOQ.

- **UI kebuka di port HTTPS**: belum terverifikasi. Fix pemilihan
  port + build hijau bukan bukti UI tampil; bridge storage bisa jadi
  penghalang berikutnya. Bila masih hitam/unauthorized, log host
  mencatat semua kandidat port + klasifikasinya.

- **Bridge storage UI**: shim menyediakan `window.__APP_CONFIG__`,
  `__AG_ENDPOINTS__`, `__AG_CSRF__`, tema, `nativeStorage` persisten
  di host per profil (v0.3.0), dan `electronUpdater` no-op jujur.
- **OAuth callback**: link login dibuka di browser default; apakah
  callback-nya kembali ke core dengan benar belum dites.
- **Voice/mic**: izin mic diteruskan ke WebView2/Windows apa adanya;
  fitur voice UI belum dites.
- **Self-update host**: cek Releases, banner, unduh + verifikasi
  SHA-256 digest, ganti exe, dan restart belum pernah dijalankan
  end-to-end di Windows asli. Pengguna v0.2.0 update manual sekali ke
  v0.2.1. Update core Antigravity tetap lewat installer resmi; setelah
  update, AgyHost otomatis memakai core baru.
- **Tray + perintah `antigravity`**: ikon/menu tray, tutup-ke-tray,
  shim cmd, dan penambahan PATH user belum terverifikasi di LOQ.
- **Plugin**: plugin resmi dari UI core belum dites di host ini (lihat
  bagian Plugin).
- **Sidecars**: flag `--enable_sidecars` diteruskan seperti host resmi,
  tapi perilaku sidecar (browser agent, dll) di bawah host ini belum
  dites.
- **Format output/log core**: parsing port mengandalkan pola
  `127.0.0.1:<port>` di stdout/stderr core dan tambahan isi
  `language_server.log`. Bila versi core mengubah formatnya, host akan
  timeout dengan pesan error dan log untuk diagnosis.
- **Deteksi versi**: dari FileVersionInfo `Antigravity.exe`; bisa meleset
  dari versi core sebenarnya. Override `--ide-version` tersedia.
- **RAM total**: belum diukur. Host-nya kecil secara desain, core Go
  Google tetap apa adanya.

## Struktur

```
src/main.rs   jendela tao + WebView2, state profil/provision, navigasi terkunci
src/core.rs   locate/spawn core, parse port, probe skema, cek versi, csrf
src/profile.rs profil akun: slug, metadata profiles.json, home per profil
src/provision.rs unduh+verifikasi+install core resmi saat first-run
src/splash.rs splash, pemilih profil, provision, error, banner update
src/update.rs self-update dari GitHub Releases (semver, digest SHA-256)
src/tray.rs   system tray Win32 (menu, tutup ke tray)
src/cli.rs    shim perintah antigravity/agyhost + PATH user
assets/       logo A kiriman pemilik repo di atas latar merah api (.ico exe, .png, .rgba jendela)
build.rs      pasang ikon exe Windows via winresource
src/shim.rs   shim JS bridge (config, storage, updater no-op, mic)
src/win.rs    job object, FileVersionInfo, ShellExecute, message box
src/log.rs    log file host
```

Dependensi sengaja minimal: `wry`, `tao`, `getrandom`, dan `windows-sys`
(khusus Windows). Versi wry/tao di-pin persis karena API-nya sering
berubah antar-minor.
