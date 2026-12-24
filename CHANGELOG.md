# Changelog AgyHost

## v0.4.14 — 24 Des 2026 (ZIP TEST, belum rilis)

- **Tidak kelogout lagi sesudah End Task/restart**: akar bug vault
  basi menimpa grant aktif yang lebih segar (core me-renew + rotasi
  refresh token, host di-End Task sebelum snapshot; snapshot lama
  cuma 2 menit sesudah core siap dan tidak ada saat tutup).
  Sekarang snapshot grant lengkap berkala tiap 30 detik selama
  signed-in + sebelum tutup/quit/relaunch/update; startup bila
  grant aktif email sama lebih segar dari vault, grant aktif
  di-snapshot ke vault dan store tidak ditimpa, spawn tanpa login.
  Rollback pending startup akun yang sama tidak lagi membersihkan
  sesi valid. Diagnostik startup di log host tanpa nilai token.
- ZIP test saja, belum publish.

## v0.4.13 — 23 Des 2026 (ZIP TEST, belum rilis)

- **Create Project Add Folder bisa lagi**: akar bug bridge dialog
  shim stub mengembalikan objek Electron `{canceled,filePaths}`,
  padahal preload resmi `showOpenDialog` mengembalikan
  `Promise<string|undefined>` dan `showOpenMultipleFolderDialog`
  `Promise<string[]>`; UI jatuh ke attach-media dan folder kosong
  ditolak "Invalid Media ... Folder is empty". Sekarang picker
  folder Windows asli IFileOpenDialog (multi-select untuk multiple),
  folder kosong tetap valid project, host hanya return path tanpa
  membaca isi folder. Devlog method + jumlah folder hasil.
- ZIP test saja, belum publish.

## v0.4.12 — 23 Des 2026 (ZIP TEST, belum rilis)

- **Callback proxy host persisten sesi login core**: listener host
  hidup 10 menit melewati refresh account manager/restart core,
  menerima callback manual maupun refresh halaman callback Chrome
  sesudah listener core mati, antrean path+query terenkripsi di
  memori saja, diteruskan ke listener core terbaru saat core siap.
  Countdown tampil di account manager. Code/state tidak di-log.
- **Kartu akun manual tidak hilang**: profiles.json merge anti-store
  basi + backup/fallback + verifikasi baca-balik + tombstone hapus;
  rekonsiliasi kartu dari vault persisten saat startup/refresh.
- **Tambah akun manual tidak masuk akun utama lagi**: akar bug
  state.vscdb/app_storage tidak ikut dibersihkan. Sekarang
  deep-clear SEMUA store (file token, CredMan legacy+unified,
  kunci auth state.vscdb, onboarding app_storage, sesi/storage)
  + verifikasi identitas kosong sebelum spawn, wajib Welcome +
  email kartu kosong, hasil login wajib beda dari akun sebelumnya
  dan tidak duplikat kartu lain atau berhenti + rollback. Log
  diagnostik fingerprint email per store (tanpa email/token utuh).
  Vault lama slug profil baru dibackup, tidak diinjeksi diam-diam.
- **Tambah akun Google (auto OAuth)**: klik tombol, listener host
  persisten 10 menit, callback localhost otomatis, tukar code,
  email userinfo, kartu/profil + vault dibuat otomatis, langsung
  switch token. Client secret TIDAK di-hardcode repo publik:
  runtime dari settings/env user atau instalasi resmi Antigravity
  milik user (memori saja, tidak dicatat). Risiko impersonation
  client Antigravity/anti-abuse/ToS sedang-tinggi, konfirmasi dulu.
- Test dummy: callback proxy refresh/restart listener, kartu
  persisten/rekonsiliasi vault, dua akun deep-clear semua store,
  auto OAuth callback -> profil+vault. ZIP test saja, belum publish.

## v0.4.11 — 23 Des 2026 (ZIP TEST, belum rilis)

- **Akun manual login resmi tertangkap penuh**: snapshot grant
  lengkap dari semua store sesudah signed-in (email store kosong
  diikat email UI), email tampil di kartu akun, badge Sudah login
  wajib vault ber-refresh_token. Switch akun Sudah login tidak
  lagi splash "belum login".
- **Antigravity resmi jalan = switch berhenti** sebelum store
  kredensial ditulis, dengan instruksi tutup app resmi; sesi
  akun aktif tidak diubah.
- **CoreRenew/grant tujuan gagal** (core kembali Welcome):
  rollback grant akun sebelumnya ke semua store, berhenti di
  account manager dengan error jelas, sesi aktif tidak dibuang.
- Termasuk fix v0.4.10 listener OAuth host 10 menit + callback
  manual ke handler host. ZIP test saja, belum publish.

## v0.4.10 — 23 Des 2026 (ZIP TEST, belum rilis)

- **Listener OAuth host tidak cepat tutup**: hidup 10 menit penuh
  atau sampai batal manual; request buruk/favicon/callback basi
  tidak membunuhnya, hanya penolakan Google ber-state sama yang
  fatal. Account manager menampilkan port listener + countdown +
  tombol Batalkan login Google.
- **Callback manual diarahkan benar**: sesi OAuth host aktif =
  callback ditempel diteruskan ke handler OAuth host (bukan
  listener core); port beda ditolak sebagai callback sesi lama.
  Error membedakan listener OAuth host tutup vs listener core.
- ZIP test saja; publish hanya sesudah switch dua akun terbukti
  di LOQ.

## v0.4.9 — 23 Des 2026 (ZIP TEST, belum rilis)

- **Switch tidak mentok client_secret**: access vault masih segar
  dipakai langsung tanpa refresh host; access kedaluwarsa/kosong
  tanpa secret ditulis wrapper lengkap expiry lampau ke semua
  store dan core resmi me-renew sendiri dari refresh_token (pola
  agy-switcher di laporan riset). Refresh di host hanya bila
  secret memang tersedia. Import JSON tanpa secret tidak lagi
  gagal validasi; verifikasi email terjadi saat switch.
- ZIP test saja; publish hanya sesudah switch dua akun terbukti
  di LOQ.

## v0.4.8 — 22 Des 2026 (ZIP TEST, belum rilis)

- **Switch account satu transaksi sesuai laporan riset**: refresh
  grant tujuan dulu (access segar + verifikasi email userinfo),
  core lama dimatikan + ditunggu exit, tulis SEMUA store format
  benar — Credential Manager `gemini:antigravity` + unified
  2.40+ (+ marker), file jetski wrapper
  `{token:{access_token,refresh_token,expiry},auth_method:consumer,id_token_email}`,
  classic `antigravity-oauth-token` bila folder ada,
  `oauth_creds.json`, `google_accounts.json`, `state.vscdb`
  (backup `.vscdb.backup` + folder credential-backup), onboarding
  `app_storage.json` — verifikasi baca-balik, spawn sekali,
  verifikasi email UI tujuan; beda berhenti di account manager
  tanpa restart kedua. Project/conversation/workspace sama,
  tidak disentuh.
- **Slug vault satu sumber dari email** (fix import slug mismatch
  + adopsi vault yatim), import parser terstruktur
  Rustivity/Tools/Manager/9router, refresh wajib `1//`, validasi
  refresh+userinfo, dedup email; akun invalid dilaporkan gagal.
- **Generation guard event auth**: event signed-in/no-model/login
  generasi lama dibuang, loop guard hanya direset switch manual.
- **Snapshot hanya store pasti** (keyring/jetski wrapper), email
  kosong/beda ditolak, token_owner berubah sesudah identitas UI
  terbukti, klik akun aktif identitas beda memaksa injeksi ulang.
- **Add account utama** login resmi core lalu vault / import
  tervalidasi; OAuth host ditandai eksperimental berisiko dengan
  konfirmasi, bukan default.
- ZIP test saja; publish hanya sesudah switch dua akun terbukti
  di LOQ.

## v0.4.7 — 22 Des 2026

- **Loop switch dihentikan**: switch/tambah akun maksimal 1 restart
  otomatis. UI masuk tapi "No Model Selected" dianggap belum siap;
  sesudah 1 restart tetap begitu, host berhenti di account manager
  dengan error jelas, tidak splash pindah berulang.
- **Tambah akun Google ala 9router**: tombol di account manager
  membuka OAuth Google di browser default dengan listener callback localhost:<port acak>/callback ala 9router, menukar code jadi refresh_token, mengambil
  email userinfo, menyimpan vault DPAPI. UI Antigravity tidak perlu
  dibuka. Parameter client_id/scopes/PKCE terbukti dari REA host
  resmi; client secret tidak di-hardcode — bila Google menolak
  tukar token, isi `google_client_secret` (opsional
  `google_client_id`) di settings.json AgyHost atau env
  `AGY_GOOGLE_CLIENT_SECRET`. Import/export JSON tetap. Callback manual menerima /auth/callback, /oauth/callback, dan /callback; port terdeteksi ditampilkan.
- Chat/project tidak disentuh.

## v0.4.6 — 22 Des 2026

- **Tambah akun benar-benar sampai layar login**: pembersihan sesi
  dalam untuk akun tanpa vault — file token kandidat, file
  sesi/state auth core di `~/.gemini` + AppData Antigravity,
  kunci auth di nativeStorage host + `app_storage.json` Electron,
  dan target Credential Manager antigravity/jetski/gemini.
  REA host resmi: data core `~/.gemini/<app_data_dir>`, storage UI
  `app_storage.json` di userData Electron; tidak ditemukan
  keytar/safeStorage di host resmi.
- **Chat/project tidak disentuh**: guard eksplisit folder
  brain/projects/conversations/workspace/settings/chat dan file
  settings/config; semua file yang disentuh dibackup ke
  `%LOCALAPPDATA%\AgyHost\session-backup\<epoch>`, storage
  dibackup `.bak`, vault akun lama aman. Path yang dibersihkan
  tercatat nama file-nya di log host.
- **Tombol "Bersihkan sesi & login ulang"** di account manager
  bila akun baru masih terbaca login lama, dengan konfirmasi.
- **Pulihkan Projects + satu folder bersama**: tombol di account
  manager dan tray. Merge kunci project/workspace dari storage
  legacy/.bak ke storage bersama, salin file data profil lama
  yang belum ada ke `~/.gemini/antigravity` tanpa menimpa dan
  tanpa menghapus sumber. Home, app_data_dir, dan
  nativeStorage/localStorage mirror sama untuk semua akun
  token-swap. Lokasi data yang dicek tercatat di log host
  (tanpa isi chat).
- **Redesign account manager/splash**: kartu akun bersih modern,
  badge kecil, tombol konsisten, section Tambah akun / Import /
  Callback rapi, responsif, tanpa box kusam bertumpuk.

## v0.4.5 — 22 Des 2026

- **Overlay callback di layar login core**: sesudah logout/login
  ulang user masuk halaman login core dan account manager tidak
  terjangkau, jadi shim menampilkan panel kecil Rustivity pojok
  kiri bawah berisi input "Tempel URL callback localhost", tombol
  Kirim callback, dan tombol Account manager, tanpa menutupi
  tombol login. Ctrl+Shift+A dan tray Ganti akun/Kelola akun
  tetap bisa membuka account manager dari layar login.
- **Tray "Masukkan URL callback…"**: dialog input Windows sebagai
  jalur cadangan. Validasi/redaksi sama seperti kolom callback
  account manager: hanya http://localhost:<port>/auth/callback?...
  atau 127.0.0.1, query/state/code tidak di-log dan URL tidak
  disimpan, input overlay dikosongkan sesudah kirim, hasil
  sukses/gagal jelas.

## v0.4.4 — 22 Des 2026

- **Account manager responsif + kartu kompak**: kartu akun
  max-width 560px, layout flex wrap, badge sebaris tidak
  bertumpuk, tombol Export/Hapus/Switch di baris aksi sendiri,
  logo tidak kepotong atas, nyaman di jendela kecil maupun besar.
- **Dialog login belum selesai tidak nyangkut**: app shell UI
  (Projects/New Conversation/input Ask anything/model picker)
  = signed-in dan menang; state login-screen lama dibersihkan
  (auth:clear). Dialog hanya bila Welcome + Continue with
  Google benar-benar tampil saat itu.
- **Export token selalu plaintext** {email, refresh_token}
  kompatibel Antigravity Tools dengan peringatan keras; tidak
  ada export terenkripsi/dpapi_b64. Refresh_token diekstrak
  dari file token core lokal bila belum terparse. Import lama
  {email, dpapi_b64} tetap didukung (hanya user Windows sama).
- **Kolom callback localhost**: di account manager ada input
  "Tempel URL callback localhost" + tombol Kirim callback.
  Host validasi ketat http://localhost:<port>/auth/callback?...
  atau 127.0.0.1, meneruskan GET ke listener core lokal,
  query/state/code diredaksi dari log, URL tidak disimpan,
  hasil sukses/gagal jelas.

## v0.4.3 — 22 Des 2026

- **Tambah akun tidak lagi bocor login akun lama**: akun baru /
  switch ke akun tanpa vault menghapus SEMUA kandidat token core
  hasil discovery, memverifikasi file benar-benar hilang (devlog
  nama file + hasil), lalu spawn core wajib sampai layar login
  Welcome to Rustivity. Badge tetap Belum login sampai login baru.
- **Snapshot token hanya email terikat**: snapshot berkala dan
  snapshot sebelum switch hanya untuk akun yang signed-in UI-nya
  sama dengan email terikat akun itu. Token lama tidak pernah
  di-snapshot ke vault akun baru sebelum login baru terdeteksi.
- **Sesi lama ditolak**: akun baru yang langsung signed-in tanpa
  layar login dianggap bocor; host tidak menandai/snapshot,
  membersihkan token terverifikasi dan me-restart core.
- **Email kartu tidak tertimpa akun aktif**: email hanya berubah
  bila login baru terdeteksi sesudah layar login akun itu (atau
  sudah terikat email yang sama). Akun dengan email sama ditandai
  "Email sama dengan akun lain", tidak diklaim akun berbeda.
- **Export token**: tombol Export token per akun + Export semua
  token di account manager, format JSON array
  `{email, refresh_token}` kompatibel Antigravity Tools, dialog
  simpan Windows, konfirmasi + peringatan keras file plaintext
  berisi kredensial jangan share. Vault yang hanya byte token
  core tanpa refresh_token terparse dijelaskan jujur dan
  ditawarkan export vault terenkripsi DPAPI terpisah. Nilai
  token tidak pernah masuk log.
- **Migrasi legacy sekali**: token home terisolasi lama tidak
  bangkit lagi untuk slug yang dibuat ulang, dan tidak pernah
  dimigrasikan ke akun target yang sedang dibuka. Hapus akun
  juga menghapus file token legacy-nya.

## v0.4.2 — 22 Des 2026

- **"Welcome to Antigravity" jadi "Welcome to Rustivity"** di
  heading layar login (patch DOM shim, hanya heading persis;
  terms/conversation tidak disentuh).
- **Akun sudah login tidak lagi dibilang belum login**: shim
  mendeteksi signed_in dari UI (email/plan/Sign Out tampil),
  host menandai akun aktif Sudah login dan menyimpan emailnya
  di kartu akun (email tidak ditulis ke log). Dialog login
  belum selesai hanya muncul bila benar-benar di layar login.
- **Snapshot token agresif**: kandidat file token core dicari
  di `~/.gemini` + AppData Antigravity (nama jetski/oauth/
  token/auth), kandidat terbaru di-snapshot ke vault DPAPI
  saat switch dan berkala; devlog mencatat nama file + ukuran
  saja, tanpa isi.
- **Wording dialog login diperjelas** tanpa jargon: core tidak
  dimatikan saat login Google berjalan tanpa konfirmasi
  eksplisit, dan fallback "Copy sign-in link" / "Enter
  authorization code" ditampilkan bila halaman sesudah login
  di Chrome error.

## v0.4.1 — 22 Des 2026

- **Switch account dirombak jadi token-swap satu folder** (kaya
  Antigravity Tools): satu home/data bersama untuk semua akun
  (project/conversation/setting sama), yang diganti hanya token
  core. Klik akun = snapshot token akun sekarang, injeksi token
  akun tujuan, restart core, UI refresh. Desain lama home
  terisolasi per profil dibuang karena core mengabaikan env home
  di Windows sehingga dua profil terasa sama dan badge login
  bohong ("Belum login" padahal sudah login).
- **Vault token DPAPI**: token per akun di
  `%LOCALAPPDATA%\AgyHost\tokens\<slug>.bin` terenkripsi DPAPI
  user-scope. Host menyalin byte apa adanya, tidak parse/log/
  menampilkan isi token. Backup token sebelum injeksi + rollback
  bila spawn core gagal. Badge Sudah login dari vault/token aktif.
- **Tambah akun**: simpan token sekarang, kosongkan token aktif,
  restart ke layar login; token akun baru otomatis tersimpan ke
  vault sesudah login. **Hapus akun** = hapus vault saja.
- **Migrasi profil lama**: token home terisolasi diimpor ke vault
  bila ada; folder profil lama tidak dihapus otomatis.
- **Format akun Antigravity Tools**: vault menyimpan email +
  refresh_token terenkripsi DPAPI (byte token core utuh hanya
  fallback injeksi), import array JSON email+refresh_token dari
  file di account manager, email akun tampil di kartu akun.
  Switch menulis token akun tujuan ke lokasi core lalu restart.
- Peringatan keamanan di README: host kini menyimpan salinan
  token terenkripsi DPAPI; jangan share folder `tokens`.

## v0.4.0 — 22 Des 2026

- **Cek update tidak lagi dialog menakutkan**: curl tidak memakai
  `-f` lagi (dulu HTTP error jadi "curl exit code: 22" tanpa
  konteks). HTTP status + cuplikan body ditangkap dan
  diklasifikasikan Bahasa Indonesia: 403 rate limit, 404, 429,
  5xx server GitHub, DNS/offline/timeout/TLS. Retry sekali jeda
  singkat untuk error sesaat, User-Agent jelas
  (`Rustivity/<versi>`), hasil cek sukses di-cache 10 menit.
  Cek background gagal hanya masuk log; dialog hanya untuk cek
  manual tray/menu Rustivity.
- **Fallback tanpa GitHub API**: bila API gagal (mis. rate
  limit), cek update membaca feed Atom Releases, lalu halaman
  HTML Releases, untuk tag terbaru. Asset URL mengikuti pola
  `releases/download/<tag>/AgyHost-windows-portable.zip`.
  Jalur fallback tidak punya digest API, jadi banner-nya
  mengarahkan **Buka halaman Releases** — update otomatis
  tidak dipasang tanpa verifikasi SHA-256.

## v0.3.9 — 22 Des 2026

- **Discord RPC deteksi agresif**: scan dokumen utama + iframe same-origin UI core tiap 1 detik. Project dari breadcrumb header, folder sidebar berisi conversation aktif, atau document.title (nama chat tidak dipakai). Model dari pola nama model di seluruh UI, prioritas area input bawah. Devlog mencatat kandidat project/model buat diagnosis; fallback tidak menimpa nilai yang sudah terdeteksi.

## v0.3.8 — 22 Des 2026

- **Discord RPC project + model beneran**: details hanya nama
  project/workspace aktif dari breadcrumb header
  ("GensEx / Casual Greeting" -> "GensEx") atau document.title
  ("Judul chat - Project - Antigravity" -> project), bukan nama
  conversation/chat. State = model aktif persis label model
  picker area input bawah (contoh "Gemini Helium Medium"),
  terupdate saat project/model berubah (MutationObserver +
  interval 2 detik). Devlog baris `rpc project=... sumber=...`
  dan `rpc model=...` buat diagnosis. Fallback "Workspace" /
  profil + versi hanya bila benar-benar tidak terdeteksi.

## v0.3.7 — 22 Des 2026

- **Ikon A gradien api**: logo A kiriman pemilik repo di-recolor
  krem → kuning → oranye → merah membara menyatu tema splash
  merah api (sebelumnya A pelangi di atas background api, beda
  warna). `assets/icon.png`, `icon.ico` semua ukuran,
  `icon-64.rgba`, dan logo splash diregenerasi.
- **Dialog RAM jujur**: menu tray Lihat pemakaian RAM sekarang
  menampilkan **private working set** per grup (host, core+sidecar,
  WebView2) + total private bytes + 5 proses terbesar, bukan
  working set mentah yang menghitung halaman shared dobel
  (dialog lama pernah menampilkan 910,9 MB yang menyesatkan).
- **Discord Rich Presence**: IPC lokal `discord-ipc-0..9`,
  activity Rustivity + profil aktif (tanpa email) + versi,
  asset key `rustivity`, toggle tray/menu Rustivity, reconnect
  backoff. Client ID dari settings `discord_client_id`/env
  `AGY_DISCORD_CLIENT_ID`; tanpa client ID fitur nonaktif dengan
  petunjuk setup di README.
- **Mode hemat RAM tidak lagi mematikan GPU**: di LOQ Yoga
  `--disable-gpu`/software rendering menaikkan RAM sampai ~1 GB.
  Mode ini kini eksperimental, hanya heap JS 128 MB + cache
  lebih kecil, labelnya tidak menjanjikan turun; setting lama
  yang aktif bisa dimatikan dari tray/menu Rustivity (restart).

## v0.3.6 — 22 Des 2026

- **Banner update bisa ditutup beneran**: tombol **Nanti** dan
  **X** menghapus elemen banner total (bukan `display:none`) dan
  menandai versi itu di-dismiss, jadi timer berkala host tidak
  menghidupkannya lagi di sesi yang sama dan tidak ada layer sisa
  yang menelan klik/drag halaman di bawahnya (bug LOQ: sesudah
  klik update, account manager tidak bisa diklik/dipindah).
  Banner error juga selalu punya Tutup/X. Banner tetap kecil di
  pojok kanan bawah, bukan overlay full-screen.
- **localStorage di origin opaque**: shim di halaman inline
  splash/pemilih akun (`about:blank`, origin null) tidak lagi
  menyentuh `localStorage`/`Storage` sama sekali — mirror/migrasi
  hanya di origin loopback core. Error `SecurityError: Failed to
  read the 'localStorage' property` hilang dan tidak bisa
  membunuh script pemilih akun.
- **Drag jendela dari account manager**: seluruh area kosong
  halaman inline (splash/pemilih/error) bisa buat drag, double-
  click maximize tetap; elemen interaktif (kartu akun, tombol,
  input, devlog, banner) tidak ketelan drag. UI core tetap drag
  dari area kosong baris atas.
- **Badge login Akun utama jujur**: kandidat token ditambah
  AppData Local; bila token Akun utama tidak ketemu di kandidat
  mana pun statusnya "Status login tidak diketahui", bukan
  "Belum login" (core bisa signed_in lewat jalur lain). Profil
  tambahan tetap "Belum login" bila tokennya tidak ada.

## v0.3.5 — 22 Des 2026

- **Menu Fitur Rustivity hanya item klik**: item info yang tidak
  bisa diklik (Tray + tutup ke tray, Self-update dari GitHub
  Releases, Single-instance, Title bar terpadu) dibuang dari
  dropdown menu Rustivity atas permintaan Yoga. Yang tersisa
  semua beraksi: Account manager, Zoom in/out/reset, Devlog,
  Mode hemat RAM, Cek update Rustivity.
- **Mode hemat RAM dari menu**: itemnya sekarang toggle beneran
  (ipc `settings:toggleLowRam`, sama seperti tray): setting
  `low_ram` disimpan, centang tray ikut sinkron, ada
  pemberitahuan berlaku sesudah restart.
- **Storage anti-wipe (Projects hilang sesudah update)**: hasil
  merge kosong tidak pernah menimpa storage host yang berisi;
  file storage rusak/terlalu besar dibackup ke `.bak` sebelum
  ditimpa dan snapshot-nya jatuh ke backup; merge yang menghapus
  banyak kunci atau menyusutkan file >50% membuat backup `.bak`
  dulu. `localStorage.clear()` UI tidak lagi memirror hapus kunci
  project/workspace/conversation/recent, restore localStorage
  tidak menimpa kunci yang baru ditulis UI sesi itu. Log host
  mencatat total kunci storage + backup dibuat; devlog mencatat
  jumlah kunci snapshot. Slug profil dan `--app_data_dir` tidak
  berubah antar-update (default tetap `antigravity`), folder data
  resmi tidak disentuh. README dapat bagian pemulihan Projects
  hilang.

## v0.3.4 — 22 Des 2026

- **Branding Rustivity**: nama tampilan AgyHost sekarang
  **Rustivity**. Label menu bar UI core "Antigravity" jadi
  "Rustivity" (patch DOM shim + MutationObserver, hanya menu
  bar baris atas dan dropdown-nya; kata Antigravity di
  conversation/settings/terms tidak disentuh), item
  "Version 2.42.0.0" jadi "Rustivity v<versi host> · Core
  <versi core>", judul jendela/splash/tray "Rustivity
  (AgyHost)".
- **Fitur Rustivity di dropdown menu**: account manager
  (Ctrl+Shift+A), zoom in/out/reset (Ctrl++/Ctrl+-/Ctrl+0),
  devlog (Ctrl+Shift+L), dan cek update bisa diklik langsung
  dari menu; mode hemat RAM, tray + tutup ke tray, self-update
  GitHub Releases, single-instance, dan title bar terpadu
  ditampilkan sebagai info.
- **Check for Updates** di menu UI core sekarang mengecek update
  host AgyHost dari GitHub Releases (ipc `update:check`, sama
  seperti tray Cek update), bukan updater Electron core.

## v0.3.3 — 22 Des 2026

- **Jendela cmd/console disembunyikan**: semua proses anak yang
  di-spawn host (core `language_server`, `curl.exe` unduhan/cek
  update, PowerShell verifikasi tanda tangan + ekstrak ZIP update
  dengan `-WindowStyle Hidden`, `reg.exe` PATH, installer silent,
  relaunch/self-update) memakai `CREATE_NO_WINDOW`, jadi tidak
  ada jendela hitam berkedip yang bikin orang mengira virus.
  Host sendiri binary GUI (`windows_subsystem`), mode CLI tetap
  menempel konsol parent untuk output. Membuka browser/folder/log
  tetap terlihat karena memang diminta user. Sidecar yang
  di-spawn core Google sendiri di luar kendali host.

## v0.3.2 — 22 Des 2026

- **Optimasi RAM WebView2** (screenshot Yoga: WebView2 total
  358,3 MB — renderer 226,6 MB, GPU 87,8 MB, Manager 28,8 MB;
  host Rust ~3,5 MB + core ~192 MB, total ≈554 MB vs resmi
  746,1 MB). Default aman: fitur Edge tak terpakai dimatikan
  (OOUI, SmartScreen, Translate, MediaRouter, sync, component
  update, optimization hints, autofill server), disk cache 32 MB
  + media cache 8 MB, heap JS renderer dibatasi 256 MB, crash
  reporter mati (Crashpad), satu renderer process. GPU tetap
  hidup di default supaya scroll/animasi tidak pindah ke CPU.
- **Mode hemat RAM agresif**: toggle tray **Mode hemat RAM** atau
  flag `--low-ram` (tersimpan `low_ram` di settings, berlaku
  sesudah restart): `--disable-gpu` (GPU process ~88 MB hilang,
  render software), heap JS 128 MB, cache lebih kecil, akselerasi
  video mati. `--disable-software-rasterizer` sengaja tidak
  dipakai karena digabung `--disable-gpu` bisa menghilangkan
  jalur raster (halaman kosong); software rasterizer justru
  pengganti GPU di mode ini. Voice/login tidak disentuh.
- **Menu tray "Lihat pemakaian RAM"**: ringkasan working set
  host Rust + core/sidecar + WebView2 + total, gaya Task Manager,
  juga dicatat ke log host. Proses di luar pohon AgyHost (mis.
  Antigravity resmi) tidak dihitung.
- **Fix hapus profil gagal "Access is denied (os error 5)"**:
  profil aktif yang core-nya jalan dimatikan + ditunggu exit
  dulu sebelum hapus; hapus di-retry beberapa kali jeda singkat;
  atribut read-only dibersihkan rekursif; bila folder masih
  terkunci, di-rename ke `.trash-<slug>-<waktu>` di folder
  profiles, metadata tetap dihapus, trash dibersihkan otomatis
  saat start berikutnya, pesan ke user jelas. Penghapusan tetap
  terkunci persis di dalam folder profiles.
- **Fix Akun utama badge "Belum login" padahal sudah login**:
  status login Akun utama kini mengecek beberapa kandidat lokasi
  file token core (`.gemini`, `.gemini/antigravity`,
  `.gemini/antigravity-app`, AppData Roaming Antigravity),
  metadata saja, isi token tidak pernah dibaca. Profil tambahan
  tetap home profilnya.
- README angka RAM diperbarui jujur dari screenshot Yoga; total
  selalu termasuk core, bukan host saja.
- **Modal onboarding masih muncul sesudah v0.3.0**: flag
  "One last thing…" kemungkinan ditulis UI langsung ke
  localStorage origin-bound, bukan nativeStorage. Shim kini
  memirror semua kunci localStorage ke storage host per profil
  (prefix `__ls__:`, kunci internal dikecualikan) dan
  me-restore-nya sebelum script UI jalan; kunci lama yang belum
  termirror ditangkap sekali. Devlog diagnostik storage: kunci
  updateItems, jumlah+kunci snapshot getItems (termasuk tanda
  KOSONG), kunci localStorage yang dimirror/di-restore — nama
  kunci saja, nilai tidak pernah dicatat. Hasil tulis file host
  sudah dicatat di log host sejak v0.3.0.
- Tes: tray → Lihat pemakaian RAM, bandingkan Task Manager;
  aktifkan Mode hemat RAM, restart, cek GPU process WebView2
  hilang dan UI tetap mulus; hapus profil akun kedua (termasuk
  saat aktif) harus berhasil; badge Akun utama harus Sudah login.

## v0.3.1 — 22 Des 2026

- **Zoom Ctrl+ / Ctrl- / Ctrl+0** (permintaan Yoga): Ctrl+=,
  Ctrl++, dan numpad Add memperbesar; Ctrl+- dan numpad Subtract
  memperkecil; Ctrl+0 reset 100%. Langkah 10%, rentang 50%–200%,
  diterapkan ke WebView2 native (wry `zoom`), indikator persen
  tampil sebentar, level tersimpan global di `settings.json`
  (`zoom_percent`) dan diterapkan lagi saat buka/switch akun.
  `electronNative.zoomIn/zoomOut/resetZoom/getZoomLevel` sekarang
  tersambung ke mekanisme yang sama, bukan stub lagi. Shortcut
  ditangkap shim di fase capture hanya untuk kombinasi itu.
- **Single-instance**: mutex Windows bernama
  `Local\AgyHost.SingleInstance`. Instance kedua memfokuskan
  jendela instance pertama (termasuk yang sembunyi ke tray) lalu
  keluar, tidak spawn core kedua. Mode CLI
  (`--list-profiles`/`--check-update`/`--install-cli`) tetap boleh
  jalan berdampingan; mutex dilepas sebelum relaunch/self-update
  supaya proses baru tidak terblokir.
- **Peringatan konflik conversation**: banner UI "This
  conversation is also open in another app" muncul karena core/app
  lain membuka data yang sama. Host kini mendeteksi proses
  `Antigravity.exe` / `language_server*.exe` asing (bukan core
  host ini dan bukan anaknya) saat Akun utama aktif, sebelum tiap
  spawn, lalu menampilkan banner peringatan kuning + baris devlog
  berisi nama proses dan pid-nya. Host tidak membunuh proses user
  tanpa izin; tutup app resmi/instance lain dulu. README dapat
  bagian Troubleshooting untuk banner ini.
- **Tab browser internal hitam**: investigasi REA preload resmi —
  browser internal adalah WebContentsView guest Electron
  (`electronNative.wcvBrowser`) + `actuatorProxy`, dan computer
  preview (`agyComputerPreview.open`) me-reject
  `SIDECAR_MISSING: ...` bila sidecar tidak ada. Shim lama tidak
  punya `wcvBrowser`/`actuatorProxy` sama sekali dan
  `agyComputerPreview.open` resolve null, jadi pane menunggu
  hitam tanpa keterangan. Sekarang bridge itu ada dan menolak
  jujur `SIDECAR_MISSING` (pane menampilkan error), navigasi URL
  browser internal dibuka di browser default sekali per URL.
  Kunci navigasi top-level host tidak dilonggarkan; iframe bukan
  jalur aman (google.com menolak di-frame). README mencatat
  keterbatasan browser/computer-use ini apa adanya.
- Tes: Ctrl+ beberapa kali (indikator naik 110%, 120%, …), Ctrl-
  turun, Ctrl+0 kembali 100%, tutup/buka lagi zoom tetap;
  jalankan AgyHost.exe kedua kali — jendela pertama fokus, tidak
  ada core kedua; buka Antigravity resmi lalu AgyHost Akun utama —
  banner peringatan konflik tampil.

## v0.3.0 — 22 Des 2026

- **Fix onboarding "One last thing before getting started…" muncul
  tiap buka** (laporan Yoga: modal itu spam tiap membuka AgyHost).
  Akar: `nativeStorage` shim berbasis `localStorage` WebView2,
  sedangkan origin UI `http://127.0.0.1:<port acak>` berubah tiap
  spawn core, jadi localStorage origin lama tidak terbaca dan flag
  onboarding selesai hilang tiap buka.
- `nativeStorage` sekarang persisten di host per profil:
  `%LOCALAPPDATA%\AgyHost\storage\<slug>.json` (Akun utama slug
  `default`; folder data resmi Antigravity tidak disentuh). Host
  membaca snapshot saat spawn profil dan menyuntikkannya ke shim
  lewat fragment runtime (snapshot besar via evaluate_script,
  `getItems` menunggu maks 5 detik); `updateItems` mengirim changes
  via ipc `storage:update:<slug>:<json ter-encode>`, host merge ke
  file secara atomik (tmp+rename), null = hapus. Validasi object
  JSON + batas ukuran (update 1 MiB, file 4 MiB); isi item tidak
  pernah dicatat ke log, kunci saja.
- Migrasi sekali: bila file host kosong, shim membaca localStorage
  lama di origin saat ini dan mengirimnya ke host untuk disimpan.
- Storage sinkron `__AGY_HOST__.storage` yang dulu juga
  localStorage origin-bound dipindah ke mekanisme persisten yang
  sama (`<slug>.sync.json`).
- Port tetap sengaja tidak dipakai (tabrakan antar profil/instance).
- Tes: klik **Continue** onboarding sekali, tutup/buka lagi AgyHost
  (atau switch akun bolak-balik), modal tidak muncul lagi.

## v0.2.9 — 22 Des 2026

- **Account manager satu klik ala Antigravity-Manager secara UX,
  tanpa mengambil alih token** (Yoga membandingkan flow
  lbjlaq/Antigravity-Manager: simpan banyak token, klik akun, app
  di-refresh). Pemilih akun jadi account manager: kartu tiap akun
  (nama, badge **Aktif**/**Terakhir dipakai**, status **Sudah
  login**/**Belum login**, tombol **Masuk**/**Switch**, hapus untuk
  profil tambahan) + tombol **Tambah akun** yang jelas. Status
  login dideteksi HANYA dari metadata file token core
  (`.gemini/jetski-standalone-oauth-token`: keberadaan + ukuran);
  isi token tidak pernah dibaca/di-parse/dicatat host.
- Klik akun = switch satu klik: core lama dimatikan + ditunggu
  exit, splash **"Pindah ke <nama>…"** (plus petunjuk login bila
  profil tujuan belum login), core profil tujuan spawn, UI refresh
  otomatis. Akun yang sudah login tidak minta login ulang;
  onboarding hanya profil baru. Klik akun yang sudah aktif dan
  core-nya jalan tidak me-restart apa pun.
- Tray: submenu **Ganti akun** berisi daftar akun (nama + status
  login, akun aktif tercentang); klik akun langsung switch tanpa
  membuka pemilih, **Kelola akun…** membuka account manager.
  Daftar tray disinkronkan tiap profil/akun berubah.
- Tambah akun flow rapi: nama → profil dibuat → langsung layar
  login core; sesudah login dan kembali ke account manager, status
  akun berubah **Sudah login**. `--list-profiles` juga mencetak
  status login.
- **OAuth callback diperkeras**: callback `localhost/auth/callback`
  adalah listener core yang sedang jalan (host resmi Electron hanya
  membuka URL dari core). Host sekarang menangani baris
  `ANTIGRAVITY_OPEN_URL: <url>` di stdout core (pola host resmi)
  dengan membuka browser default, meminta konfirmasi sebelum
  mematikan core profil yang belum login (pindah akun/tutup pemilih
  selama login bisa membuat callback `ERR_CONNECTION_REFUSED`),
  dan menampilkan petunjuk "login di Chrome, lalu kembali dan klik
  Continue" di account manager + splash profil baru.
- **Redaksi log auth**: baris output core dan URL eksternal yang
  dicatat ke log host kini diredaksi — query string URL dibuang dan
  nilai `state`/`code`/`access_token`/`refresh_token`/`csrf_token`
  diganti `<redacted>`. Sebelumnya baris core dicatat mentah.
- Beda dari Antigravity-Manager didokumentasikan di README: token
  tetap milik core per profil, host tidak menyimpan refresh token
  dan tidak menyuntikkan kredensial; tidak ada dashboard
  kuota/rotasi otomatis karena itu butuh memegang token.

## v0.2.8 — 22 Des 2026

- **Fix isolasi profil: akun kedua masih nyangkut akun pertama**
  (tes LOQ Yoga v0.2.7: UI kebuka penuh + title bar terpadu tampil,
  tapi sesudah switch/tambah akun kedua UI masih akun pertama, tidak
  muncul layar login). Profil tambahan sebelumnya hanya override env
  `HOME`+`USERPROFILE` dan `--app_data_dir` sama untuk semua profil.
  Sekarang env isolasi lengkap (`HOME`, `USERPROFILE`,
  `HOMEDRIVE`+`HOMEPATH`, `APPDATA`, `LOCALAPPDATA`, `TEMP`/`TMP`
  ke home profil, foldernya dibuat host) dan `--app_data_dir`
  per profil: Akun utama tetap `antigravity` (data resmi tidak
  berubah), tambahan `antigravity-<slug>`. Runtime fragment shim
  (home/appDataDir) mengikuti profil aktif.
- Log host mencatat tiap ipc `profile:add/select/delete` (nama/slug
  tujuan + hasil) supaya jalur switch bisa diaudit dari log/devlog:
  devlog shim sesudah switch harus menunjukkan slug profil kedua.
- Core lama dimatikan dan **ditunggu exit sungguhan** (maks 5 detik)
  sebelum spawn profil berikutnya; log mencatat pid core lama/baru,
  profil, app_data_dir, dan env isolasi tiap spawn (tanpa token).
- WebView2 user data folder tetap bersama antar profil (trade-off:
  membersihkannya tiap ganti akun menghapus storage semua profil);
  `nativeStorage` shim sudah diprefix slug profil, token login
  disimpan core di home profil.

## v0.2.7 — 22 Des 2026

- **Fix pemilih akun tidak bisa diklik / tambah akun** (devlog LOQ
  Yoga di v0.2.5: `Uncaught SyntaxError: Identifier 'ipc' has
  already been declared`, lalu klik akun `TypeError: ipc is not a
  function` dan Tambah akun `ReferenceError: addProfile is not
  defined`). Script halaman inline splash/pemilih/provision/error
  mendeklarasikan `function ipc/addProfile/delProfile/startDownload`
  di global, bentrok dengan `window.ipc` wry/shim; SyntaxError-nya
  membunuh seluruh script halaman. Sekarang semua handler ada di
  namespace `window.__agyHostPage` (satu script bersama), banner
  update memakai nama lokal `agyIpc`, dan JS status/progress
  dibungkus IIFE — tidak ada lagi deklarasi nama generik di global.
  Smoke test node dengan `window.ipc` yang sudah ada membuktikan
  addProfile/select/delete mengirim pesan ipc yang benar.

## v0.2.6 — 22 Des 2026

- **Title bar terpadu** (permintaan Yoga sesudah melihat title bar
  Windows putih dobel di atas menu bar hitam UI core: "bisa ga ini
  di gandeng? kaya jangan gitu"). Jendela frameless: menu bar UI
  core jadi baris teratas, tombol minimize/maximize/close overlay
  di kanan atas sebaris menu (hover close merah, ikon restore saat
  maximized, state juga diteruskan ke `electronNative.isMaximized`/
  `onMaximizedChange`). Drag hanya dari area kosong baris atas
  (target tanpa teks langsung dan bukan elemen interaktif, jadi
  klik menu tidak ketelan), double-click area kosong =
  maximize/restore, resize dari tepi 6px dengan kursor resize.
  Subclass Win32: `WM_NCCALCSIZE` (client memenuhi jendela),
  `WM_GETMINMAXINFO` (maximize sebatas work area, taskbar tidak
  tertutup), `WM_NCHITTEST` tepi, style `WS_CAPTION|WS_THICKFRAME`
  dipertahankan untuk Aero Snap + shadow. Splash/pemilih/error
  memakai tombol yang sama di atas tema merah api. Close tetap
  menghormati close-to-tray. Kembali ke title bar bawaan: menu tray
  **Title bar terpadu** (tersimpan di settings.json, berlaku
  sesudah restart) atau flag `--native-titlebar`.

## v0.2.5 — 22 Des 2026

- **Logo baru + latar merah api** (permintaan Yoga: gambar logo A
  gradien kirimannya sendiri, "background merah api ya"). Latar putih
  gambar dibuat transparan (feather anti-halo), logo dipasang di atas
  gradien merah api membulat untuk ikon exe (winresource, .ico
  16–256), ikon jendela, dan ikon tray.
- Splash, pemilih akun, halaman provision, dan halaman error kini
  berlatar gradien merah api gelap (bukan hitam polos) dengan logo A
  yang sama di-embed sebagai data URI PNG 192px; teks putih tetap
  kontras, kartu/tombol disesuaikan tema api. Banner update ikut
  tema merah api. Logo lama orbit+A buatan sendiri pensiun.

## v0.2.4 — 22 Des 2026

- **Overlay devlog** (permintaan Yoga sesudah UI masih blackscreen
  di v0.2.3: "kenapa ga kasih devlog? biar ketahuan"): tombol
  **devlog** pojok kanan bawah selalu tampil di splash + UI core,
  klik / **Ctrl+Shift+L** membuka panel 200 baris log terakhir
  (monospace, scroll, tombol **Salin**). Yang ditangkap: console
  log/info/warn/error/debug, `window.onerror` (pesan + file:line +
  stack), `unhandledrejection`, fetch/XHR non-2xx dan gagal jaringan
  (method + path + status saja; query/header/body/token tidak pernah
  dicatat), ringkasan `__APP_CONFIG__` tanpa csrfToken,
  DOMContentLoaded/load, dan cek 5 detik jumlah child body + panjang
  teks UI — membedakan UI crash vs RPC gagal. Semua baris devlog
  juga diteruskan ke log host via ipc (dibatasi 2000 char/baris).
- **Fix akar layar hitam: bentuk bridge shim disamakan preload
  resmi** (bukti devtools Yoga di v0.2.3: auth signed_in, network
  200, websocket 101, tapi console `this.bridge.getItems is not a
  function` + `a.onStateChanged is not a function`). Bentuk resmi
  dari REA `asar-out/dist/preload.js` (Antigravity 2.40.0):
  `nativeStorage` kini `{getItems, updateItems, onChanged}` berbasis
  satu JSON object per profil di localStorage (null = hapus,
  onChanged menerima changes, return unsubscribe);
  `electronUpdater` kini `{onStateChanged, applyUpdate,
  quitAndInstall, checkForUpdates, getState}` semua Promise dengan
  state `{type:"idle"}` jujur (update host lewat banner Releases).
  Bridge lain ditambah bentuk resminya: `nativeNotifications`,
  `dialog` (resolve canceled), `logs`, `deepLink`, `agent`,
  `extensions`, `ide`, `wsl`, `sshRemote`, `agyComputerPreview`,
  dan `electronNative` (minimize/maximize/unmaximize/close/
  toggleDevTools/openExternal/relaunch diteruskan ke host via ipc;
  sisanya stub log devlog + resolve nilai aman). Tidak ada lagi
  fungsi bridge yang throw "is not a function".
- Tray tambah **Buka log host** (membuka
  `%LOCALAPPDATA%\AgyHost\logs\agy-host.log`) dan **DevTools**
  (wry `open_devtools` saat runtime; devtools WebView2 kini selalu
  diaktifkan supaya menu itu bekerja, `--devtools` tetap diterima).

## v0.2.3 — 22 Des 2026

- **Fix UI hitam polos sesudah v0.2.2** (tes LOQ: "unauthorized"
  hilang, port HTTPS benar, tapi UI tidak render): shim mengisi
  `window.__APP_CONFIG__.csrfToken` dengan csrf awal statis dari
  saat host start, padahal tiap spawn core membuat csrf baru.
  RPC UI memakai token lama dan ditolak core. Sekarang
  `csrfToken`, `filesDir`/`home`, `appDataDir`, dan `runtimeDir`
  di app_config semuanya memakai nilai runtime per-spawn dari
  fragment `#agyhost=` (csrf + home profil aktif).
- **Diagnosis self-update diperkuat** (banner v0.2.2 tidak muncul
  di v0.2.1): log host mencatat awal + hasil cek update
  background dan tray (versi baru / tidak ada / error persisnya),
  banner ditampilkan ulang tiap 10 detik selama pending dan
  belum di-dismiss supaya tidak hilang karena navigasi
  splash -> UI, dan tray **Cek update** yang menemukan versi
  baru langsung menampilkan banner + fokus jendela.

## v0.2.2 — 22 Des 2026

- **Fix black screen "unauthorized"** (tes LOQ v0.2.1): core membuka
  dua port loopback — port HTTP extension/RPC (root-nya membalas
  `unauthorized`, RPC butuh header `x-codeium-csrf-token`) dan port
  HTTPS yang melayani UI. Host lama memakai port pertama yang
  ter-parse dari log, yang ternyata port HTTP. Sekarang host
  mengumpulkan **semua kandidat port** dari stdout/stderr core + LS
  log selama jendela 3 detik sesudah kandidat pertama (atau sampai
  port HTTPS ketemu), mengklasifikasi tiap kandidat dari petunjuk
  teks log (https/http/extension di dekat port) **dan** probe skema
  sungguhan, lalu memilih **port HTTPS** untuk UI
  (`https://127.0.0.1:<port>/?csrf_token=...`). Port HTTP hanya
  fallback terakhir bila tidak ada kandidat HTTPS, dengan peringatan
  jelas di log host. Log host kini mencatat semua kandidat +
  klasifikasi + port yang dipilih (tanpa csrf token) supaya tes
  berikutnya bisa didiagnosis dari log saja.
- Pengguna v0.2.1 menerima v0.2.2 lewat banner self-update seperti
  biasa; tidak ada perubahan profil/token.
- Belum terverifikasi di LOQ: UI core kebuka penuh sesudah fix ini,
  plus semua catatan v0.2.1 (login profil baru, switch saat jalan,
  auto-provision, self-update/tray/shim end-to-end, plugin, RAM).

## v0.2.1 — 22 Des 2026

- **Self-update dari GitHub Releases**: cek list releases
  `yogaxdd/antigravity-rust` di background saat splash/pemilih tampil
  (tidak memblokir core; gagal cek cuma log), banner "AgyHost vX.Y.Z
  tersedia" + **Update sekarang**/**Nanti**. Klik = unduh ZIP portable
  dari GitHub (progres %), verifikasi **SHA-256 terhadap digest API**
  (hilang/mismatch = berhenti, file dihapus), ekstrak PowerShell
  `Expand-Archive`, ganti exe trik rename (`.old` dibersihkan start
  berikutnya), core dimatikan bersih, restart ke versi baru. Folder
  exe tidak writable = error jelas + tombol buka halaman Releases.
  CLI `--check-update`. **Pengguna v0.2.0 update manual sekali** ke
  v0.2.1 karena v0.2.0 belum punya updater.
- **System tray**: ikon tray + menu klik kanan Bahasa Indonesia (Buka
  Antigravity, Ganti akun, Buka folder data profil, Cek update,
  Pasang perintah antigravity, centang Tutup ke tray, Keluar). Klik
  kiri/double-click tampilkan jendela. Tutup jendela (X) = sembunyi
  ke tray, core tetap jalan; Keluar dari tray mematikan core bersih.
  Centang "Tutup ke tray" tersimpan di `settings.json` (default ON).
- **Perintah `antigravity` dari cmd**: menu tray / `--install-cli`
  memasang shim `antigravity.cmd` + alias `agyhost.cmd` di
  `%LOCALAPPDATA%\AgyHost\bin\` (forward semua arg ke exe saat ini)
  dan menambahkan folder bin ke PATH user (HKCU, tanpa admin,
  idempotent, broadcast perubahan). Perintah ini membuka AgyHost
  kita, bukan Antigravity resmi.
- **Plugin**: tetap diurus core/UI Google (host tidak punya
  marketplace sendiri); plugin Akun utama harusnya kebawa, profil
  tambahan terpisah, belum terverifikasi di LOQ. Menu tray "Buka
  folder data profil" membuka folder `.gemini` profil aktif.
- Belum terverifikasi di LOQ: self-update end-to-end, tray,
  tutup-ke-tray, shim/PATH, plugin, plus semua catatan v0.2.0 (UI
  kebuka penuh, login profil baru, switch saat jalan, auto-provision,
  RAM total).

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
