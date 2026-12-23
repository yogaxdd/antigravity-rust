//! Splash, pemilih profil, halaman provision, dan halaman error inline
//! berlatar gradien merah api (permintaan Yoga) dengan logo A kiriman
//! pemilik repo, di-embed di dalam binary — tanpa file eksternal.

use crate::profile::{AccountCard, LoginStatus};

pub const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");

fn html_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const STYLE: &str = r#"
  * { box-sizing: border-box; margin: 0; padding: 0; }
  html, body { height: 100%; }
  body {
    background: radial-gradient(900px 520px at 50% -12%, rgba(247,127,0,.34), rgba(247,127,0,0) 62%),
      linear-gradient(165deg, #160708 0%, #2a0a0d 48%, #571016 100%);
    color: #fff7f2; font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
    display: flex; user-select: none; overflow: auto;
  }
  .wrap { text-align: center; padding: 34px 22px 36px; max-width: 640px; width: 100%; margin: auto; }
  .logo { width: 64px; height: 64px; object-fit: contain; filter: drop-shadow(0 12px 24px rgba(0,0,0,.5)); margin: 0 auto 12px; }
  h1 { font-size: 28px; font-weight: 650; letter-spacing: -.4px; }
  .status { margin: 10px auto 0; max-width: 520px; color: #f3c9b8; font-size: 13.5px; line-height: 1.55; }
  .dots { display: flex; gap: 6px; justify-content: center; margin-top: 18px; }
  .dots span { width: 7px; height: 7px; border-radius: 50%; background: #ffb703; animation: bounce 1.2s ease-in-out infinite; }
  .dots span:nth-child(2) { animation-delay: .15s; background: #fb8500; }
  .dots span:nth-child(3) { animation-delay: .3s; background: #ff3d2e; }
  @keyframes bounce { 0%,100% { transform: translateY(0); opacity: .45; } 50% { transform: translateY(-7px); opacity: 1; } }
  .host { margin-top: 30px; color: #d99f8a; font-size: 11.5px; }
  .error-box, .notice {
    margin: 18px auto 0; max-width: 560px; text-align: left;
    background: rgba(255,183,3,.10); border: 1px solid rgba(255,183,3,.35);
    border-radius: 16px; padding: 14px 16px; color: #ffe9d6;
    font-size: 13px; line-height: 1.55; white-space: pre-wrap; word-break: break-word;
  }
  .log-path { margin-top: 14px; color: #f3c9b8; font-size: 12.5px; word-break: break-all; }
  button {
    background: linear-gradient(90deg, #f77f00, #ffb703); color: #2b0306; border: 0;
    border-radius: 12px; padding: 10px 20px; font-size: 13.5px; font-weight: 650; cursor: pointer;
  }
  button:hover { filter: brightness(1.08); }
  button.secondary { background: rgba(255,255,255,.07); color: #fff7f2; border: 1px solid rgba(255,255,255,.16); }
  button.secondary:hover { background: rgba(255,255,255,.12); }
  .btn-row { display: flex; gap: 10px; justify-content: center; flex-wrap: wrap; margin-top: 18px; }
  .section {
    margin: 22px auto 0; max-width: 560px; width: 100%; text-align: left;
    background: rgba(255,255,255,.045); border: 1px solid rgba(255,255,255,.09);
    border-radius: 20px; padding: 18px;
  }
  .section-title { font-size: 13px; font-weight: 700; letter-spacing: .06em; text-transform: uppercase; color: #ffb59d; margin-bottom: 12px; }
  .profiles { display: flex; flex-direction: column; gap: 10px; }
  .profile {
    display: flex; align-items: center; gap: 12px; width: 100%; flex-wrap: wrap;
    background: rgba(255,255,255,.055); border: 1px solid rgba(255,255,255,.10);
    border-radius: 16px; padding: 13px 14px; cursor: pointer; color: #fff7f2; text-align: left;
    transition: background .15s ease, border-color .15s ease, transform .15s ease;
  }
  .profile:hover { background: rgba(255,255,255,.09); border-color: rgba(255,183,3,.55); transform: translateY(-1px); }
  .avatar { width: 40px; height: 40px; border-radius: 13px; flex: none; display: flex; align-items: center; justify-content: center;
    background: linear-gradient(135deg, #ffb703, #d62828); color: #fff7f2; font-weight: 750; font-size: 16px; }
  .profile .meta { flex: 1 1 200px; min-width: 0; }
  .profile .name { font-size: 15px; font-weight: 650; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .profile .sub { color: #e8bda9; font-size: 12px; margin-top: 2px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .profile .actions { display: flex; align-items: center; gap: 6px; margin-left: auto; flex-wrap: wrap; justify-content: flex-end; }
  .profile .del { background: rgba(255,255,255,.06); border: 1px solid rgba(255,255,255,.10); color: #f3c9b8;
    font-size: 12px; padding: 7px 10px; border-radius: 9px; font-weight: 600; cursor: pointer; }
  .profile .del:hover { color: #ffb703; border-color: rgba(255,183,3,.5); }
  .profile .enter { padding: 8px 16px; font-size: 13px; flex: none; }
  .badges { display: flex; gap: 5px; margin-top: 7px; flex-wrap: wrap; align-items: center; }
  .badge { font-size: 10.5px; font-weight: 650; border-radius: 999px; padding: 2px 8px; white-space: nowrap;
    background: rgba(255,183,3,.14); color: #ffcf6b; border: 1px solid rgba(255,183,3,.35); }
  .badge.login-ok { background: rgba(80,200,120,.13); color: #8fe6ab; border-color: rgba(80,200,120,.35); }
  .badge.login-no { background: rgba(255,255,255,.06); color: #e8bda9; border-color: rgba(255,255,255,.14); }
  .add-row { display: flex; gap: 10px; width: 100%; flex-wrap: wrap; }
  .add-row input { flex: 1 1 220px; min-width: 0; background: rgba(0,0,0,.28); border: 1px solid rgba(255,255,255,.14);
    border-radius: 12px; color: #fff7f2; padding: 11px 14px; font-size: 13.5px; outline: none; }
  .add-row input:focus { border-color: #ffb703; }
  .add-row input::placeholder { color: #c98f78; }
  .hint { margin-top: 12px; color: #e8bda9; font-size: 12.5px; line-height: 1.55; }
  .hint input[type=file] { margin-top: 8px; color: #f3c9b8; font-size: 12.5px; }
  .progress { margin: 22px auto 0; max-width: 560px; height: 8px; border-radius: 999px; background: rgba(255,255,255,.10); overflow: hidden; display: none; }
  .progress > div { height: 100%; width: 0%; border-radius: 999px; background: linear-gradient(90deg, #d62828, #f77f00, #ffb703); transition: width .3s ease; }
  @media (max-width: 560px) {
    .wrap { padding: 24px 14px 28px; } .logo { width: 54px; height: 54px; } h1 { font-size: 24px; }
    .section { padding: 14px; border-radius: 16px; }
    .profile .actions { margin-left: 52px; justify-content: flex-start; }
    .add-row button { flex: 1 1 auto; }
  }
"#;

// Logo A kiriman pemilik repo, di-recolor gradien api (krem-kuning-oranye-merah),
// di-embed sebagai data URI PNG 192px.
const LOGO_IMG: &str = concat!(
    "<img class=\"logo\" alt=\"\" src=\"data:image/png;base64,",
    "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",
    "\">"
);

fn page(title: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="id"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title><style>{STYLE}</style></head>
<body><div class="wrap">
{LOGO_IMG}
{body}
<div class="host">Rustivity (AgyHost) v{HOST_VERSION} · Ctrl+Shift+A ganti akun</div>
</div></body></html>"#
    )
}

/// Script halaman inline: semua handler di namespace
/// `window.__agyHostPage`. JANGAN deklarasikan nama generik
/// (ipc/addProfile/...) di global — bentrok dengan `window.ipc`
/// wry/shim dan SyntaxError-nya membunuh seluruh script halaman
/// (bukti devlog LOQ v0.2.5: pemilih akun tidak bisa diklik).
const PAGE_SCRIPT: &str = r#"<script>
window.__agyHostPage = (function () {
  function agyIpc(m) { try { window.ipc.postMessage(m); } catch (e) {} }
  return {
    ipc: agyIpc,
    startDownload: function () {
      var b = document.getElementById('agy-download');
      if (b) { b.disabled = true; b.textContent = 'Mengunduh\u2026'; }
      agyIpc('provision:download');
    },
    addProfile: function () {
      var el = document.getElementById('agy-new-profile');
      var name = (el.value || '').trim();
      if (!name) { el.focus(); return; }
      agyIpc('profile:add:' + encodeURIComponent(name));
    },
    importProfiles: function (input) {
      var f = input.files && input.files[0];
      if (!f) return;
      if (f.size > 262144) { alert('File import kepanjangan (maks 256 KB).'); return; }
      var reader = new FileReader();
      reader.onload = function () {
        agyIpc('profile:import:' + encodeURIComponent(String(reader.result || '')));
      };
      reader.readAsText(f);
    },
    sendCallback: function () {
      var el = document.getElementById('agy-callback-url');
      var url = (el.value || '').trim();
      var m = url.match(/^http:\/\/(?:localhost|127\.0\.0\.1):(\d+)\/(?:auth\/callback|oauth\/callback|callback)(?:\?|$)/);
      var info = document.getElementById('agy-callback-port');
      if (info) { info.textContent = m ? ('Port callback terdeteksi: ' + m[1]) : 'Port callback belum terdeteksi dari URL.'; }
      if (!url) { el.focus(); return; }
      el.value = '';
      agyIpc('auth:callback:' + encodeURIComponent(url));
    },
    delProfile: function (slug, name) {
      if (confirm('Hapus profil "' + name + '"?\n\nVault token akun ini akan dihapus permanen. Project/conversation bersama dan akun lain tidak terpengaruh.')) {
        agyIpc('profile:delete:' + slug);
      }
    }
  };
})();
</script>"#;

pub fn splash_html() -> String {
    page(
        "Rustivity (AgyHost)",
        r#"<h1>Rustivity</h1>
<div class="status" id="agy-status">Menyalakan core…</div>
<div class="progress" id="agy-progress"><div id="agy-progress-bar"></div></div>
<div class="dots"><span></span><span></span><span></span></div>"#,
    )
}

pub fn error_html(message: &str, log_path: &str) -> String {
    page(
        "Rustivity (AgyHost)",
        &format!(
            r#"<h1>Core gagal menyala</h1>
<div class="error-box">{}</div>
<div class="log-path">Log host: {}</div>
<div class="btn-row">
<button onclick="window.__agyHostPage.ipc('retry:')">Coba lagi</button>
<button class="secondary" onclick="window.__agyHostPage.ipc('switchAccount:')">Ganti akun</button>
</div>
{PAGE_SCRIPT}"#,
            html_escape(message),
            html_escape(log_path)
        ),
    )
}

/// Halaman first-run: core belum ada. Tombol utama mengunduh installer
/// resmi langsung dari Google (atas klik user); fallback buka halaman
/// download resmi + Coba lagi.
pub fn provision_html(tried_paths: &[String], log_path: &str) -> String {
    let tried = tried_paths.join("\n");
    page(
        "Rustivity (AgyHost)",
        &format!(
            r#"<h1>Core belum terinstall</h1>
<div class="status" id="agy-status">AgyHost adalah host Rust ringan; core Antigravity
(language_server) milik Google tidak ikut dibundel di ZIP ini.</div>
<div class="progress" id="agy-progress"><div id="agy-progress-bar"></div></div>
<div class="error-box">Klik "Download core resmi" dan AgyHost akan mengunduh
installer Windows x64 resmi langsung dari antigravity.google,
memverifikasi tanda tangan Google LLC, lalu menginstallnya silent
per-user. Setelah itu AgyHost langsung jalan sendiri — app Electron
resmi tidak pernah dijalankan AgyHost.

Path yang sudah dicoba:
{}</div>
<div class="btn-row">
<button id="agy-download" onclick="window.__agyHostPage.startDownload()">Download core resmi</button>
<button class="secondary" onclick="window.__agyHostPage.ipc('provision:openDownloadPage')">Buka halaman download resmi</button>
<button class="secondary" onclick="window.__agyHostPage.ipc('retry:')">Coba lagi</button>
</div>
<div class="log-path">Log host: {}</div>
{PAGE_SCRIPT}"#,
            html_escape(&tried),
            html_escape(log_path)
        ),
    )
}

/// Account manager: daftar kartu akun (nama, badge Aktif/Terakhir
/// dipakai, status login dari metadata file token core — isi token
/// tidak pernah dibaca host), tombol Masuk/Switch satu klik, hapus
/// untuk profil tambahan, dan tambah akun yang jelas.
/// Status sesi OAuth host aktif: port listener + sisa detik.
/// Countdown jalan di JS halaman; tombol batal kirim ipc.
#[derive(Debug, Clone, Copy)]
pub struct OAuthStatus {
    pub port: u16,
    pub remaining_secs: u64,
}

pub fn picker_html(cards: &[AccountCard], notice: Option<&str>) -> String {
    picker_html_full(cards, notice, None, None)
}

pub fn picker_html_oauth(
    cards: &[AccountCard],
    notice: Option<&str>,
    oauth: Option<OAuthStatus>,
) -> String {
    picker_html_full(cards, notice, oauth, None)
}

/// Status callback proxy host persisten sesi login core.
#[derive(Debug, Clone, Copy)]
pub struct CallbackProxyStatus {
    pub listener_port: Option<u16>,
    pub target_port: Option<u16>,
    pub remaining_secs: u64,
    pub pending: bool,
    pub delivered: bool,
}

pub fn picker_html_full(
    cards: &[AccountCard],
    notice: Option<&str>,
    oauth: Option<OAuthStatus>,
    callback_proxy: Option<CallbackProxyStatus>,
) -> String {
    let mut rows = String::new();
    for card in cards {
        let p = &card.profile;
        let initial = p
            .name
            .chars()
            .next()
            .unwrap_or('A')
            .to_uppercase()
            .to_string();
        let sub = if !p.email.is_empty() {
            p.email.clone()
        } else if p.is_default() {
            "Login + data Antigravity resmi".to_string()
        } else {
            "Token-swap · folder data bersama".to_string()
        };
        let mut badges = String::new();
        if card.is_current {
            badges.push_str(r#"<span class="badge">Aktif</span>"#);
        }
        if card.is_last {
            badges.push_str(r#"<span class="badge">Terakhir dipakai</span>"#);
        }
        let login_class = match card.login {
            LoginStatus::LoggedIn => "badge login-ok",
            _ => "badge login-no",
        };
        badges.push_str(&format!(
            r#"<span class="{login_class}">{}</span>"#,
            card.login.label()
        ));
        if card.duplicate_email {
            badges.push_str(r#"<span class="badge login-no">Email sama dengan akun lain</span>"#);
        }
        let enter_label = if card.is_current || card.is_last {
            "Masuk"
        } else {
            "Switch"
        };
        let export_btn = format!(
            r#"<span class="del" title="Export token akun ini" onclick="event.stopPropagation();window.__agyHostPage.ipc('profile:export:{slug}')">Export token</span>"#,
            slug = html_escape(&p.slug),
        );
        let delete_btn = if p.is_default() {
            String::new()
        } else {
            format!(
                r#"<span class="del" title="Hapus profil" onclick="event.stopPropagation();window.__agyHostPage.delProfile('{slug}','{name_js}')">Hapus</span>"#,
                slug = html_escape(&p.slug),
                name_js = html_escape(&p.name.replace('\\', "\\\\").replace('\'', "\\'")),
            )
        };
        rows.push_str(&format!(
            r#"<div class="profile" onclick="window.__agyHostPage.ipc('profile:select:{slug}')">
<div class="avatar">{initial}</div>
<div class="meta"><div class="name">{name}</div>
<div class="sub">{sub}</div>
<div class="badges">{badges}</div></div>
<div class="actions">{export_btn}{delete_btn}<button class="enter">{enter_label}</button></div></div>"#,
            slug = html_escape(&p.slug),
            initial = html_escape(&initial),
            name = html_escape(&p.name),
        ));
    }
    let oauth_html = match oauth {
        Some(st) => format!(
            r#"<div class="notice" id="agy-oauth-status" data-remaining="{remaining}">Login Google (OAuth host) berjalan. Listener callback Rustivity <b>http://127.0.0.1:{port}/callback</b> hidup <span id="agy-oauth-countdown">{mm}:{ss:02}</span> lagi. Selesaikan login di Chrome; kalau Chrome gagal membuka callback, tempel URL-nya di kolom Callback di bawah — diteruskan ke handler OAuth host ini, bukan core.</div><div class="btn-row"><button class="secondary" onclick="window.__agyHostPage.ipc('profile:cancel-google')">Batalkan login Google</button></div><script>(function(){{var el=document.getElementById('agy-oauth-status');var left=parseInt(el.getAttribute('data-remaining'),10)||0;var cd=document.getElementById('agy-oauth-countdown');setInterval(function(){{if(left>0)left--;var m=Math.floor(left/60),s=left%60;if(cd)cd.textContent=m+':'+(s<10?'0':'')+s;}},1000);}})();</script>"#,
            remaining = st.remaining_secs,
            port = st.port,
            mm = st.remaining_secs / 60,
            ss = st.remaining_secs % 60,
        ),
        None => String::new(),
    };
    let proxy_html = match callback_proxy {
        Some(st) => {
            let listener = st
                .listener_port
                .map(|port| format!("http://127.0.0.1:{port}/callback"))
                .unwrap_or_else(|| "menunggu port callback core".to_string());
            let target = st
                .target_port
                .map(|port| port.to_string())
                .unwrap_or_else(|| "belum diketahui".to_string());
            let state = if st.pending {
                "Callback sudah diterima dan diantre terenkripsi di memori; diteruskan ke listener core terbaru begitu core siap."
            } else if st.delivered {
                "Callback sudah diteruskan ke core."
            } else {
                "Tempel URL callback dari Chrome di kolom Callback di bawah, atau refresh halaman callback Chrome — host yang menerima."
            };
            format!(
                r#"<div class="notice" id="agy-callback-proxy-status" data-remaining="{remaining}">Callback proxy Rustivity hidup <span id="agy-callback-proxy-countdown">{mm}:{ss:02}</span> lagi. Listener host <b>{listener}</b>, target core port {target}. {state} Sesi ini tetap hidup melewati refresh account manager dan restart core.</div><script>(function(){{var el=document.getElementById('agy-callback-proxy-status');var left=parseInt(el.getAttribute('data-remaining'),10)||0;var cd=document.getElementById('agy-callback-proxy-countdown');setInterval(function(){{if(left>0)left--;var m=Math.floor(left/60),s=left%60;if(cd)cd.textContent=m+':'+(s<10?'0':'')+s;}},1000);}})();</script>"#,
                remaining = st.remaining_secs,
                mm = st.remaining_secs / 60,
                ss = st.remaining_secs % 60,
            )
        }
        None => String::new(),
    };
    let notice_html = match notice {
        Some(msg) => format!(
            r#"<div class="notice">{}</div><div class="btn-row"><button onclick="window.__agyHostPage.ipc('session:deep-clear')">Bersihkan sesi &amp; login ulang</button></div>"#,
            html_escape(msg)
        ),
        None => String::new(),
    };
    page(
        "Rustivity — akun",
        &format!(
            r#"<h1>Akun</h1>
<div class="status">Klik akun untuk langsung pindah. Satu folder data bersama;
yang diganti hanya token-nya, lalu core di-restart.</div>
{notice_html}
{oauth_html}
{proxy_html}
<div class="section"><div class="section-title">Akun tersimpan</div>
<div class="profiles">{rows}</div>
<div class="btn-row"><button class="secondary" onclick="window.__agyHostPage.ipc('profile:export:all')">Export semua token</button><button class="secondary" onclick="window.__agyHostPage.ipc('projects:recover')">Pulihkan Projects</button><button class="secondary" onclick="window.__agyHostPage.ipc('profile:repair-binding')">Perbaiki binding</button></div></div>
<div class="section"><div class="section-title">Tambah akun</div>
<div class="add-row">
<input id="agy-new-profile" type="text" maxlength="60" placeholder="Nama akun baru, mis. Akun kedua"
       onkeydown="if(event.key==='Enter')window.__agyHostPage.addProfile()">
<button onclick="window.__agyHostPage.addProfile()">Tambah akun</button>
</div>
<div class="btn-row" style="justify-content:flex-start"><button class="secondary" onclick="window.__agyHostPage.ipc('profile:add-google')">Tambah akun Google (auto OAuth)</button></div>
<div class="hint"><b>Tambah akun Google (auto OAuth)</b>: callback localhost diterima
otomatis, kartu/profil + vault dibuat otomatis, lalu langsung switch. Risiko
impersonation client Antigravity (anti-abuse/ToS sedang-tinggi); secret runtime
dari settings/instalasi resmi kamu, tidak di-hardcode. Jalur lebih aman:
<b>Tambah akun</b> manual di atas (login resmi core, deep-clear semua store,
email hasil wajib beda dari akun sebelumnya) atau import JSON.</div>
<div class="hint">Import JSON Antigravity Tools / 9router (email + refresh_token/refreshToken):<br>
<input type="file" accept=".json,application/json" onchange="window.__agyHostPage.importProfiles(this)"></div></div>
<div class="section"><div class="section-title">Callback login localhost</div>
<div class="add-row">
<input id="agy-callback-url" type="text" autocomplete="off" spellcheck="false"
       placeholder="Tempel URL callback localhost"
       onkeydown="if(event.key==='Enter')window.__agyHostPage.sendCallback()">
<button onclick="window.__agyHostPage.sendCallback()">Kirim callback</button>
</div>
<div class="hint">Kalau Chrome gagal membuka halaman sesudah login, salin URL
<b>http://localhost:&lt;port&gt;/auth/callback?...</b> dari address bar Chrome
(varian /oauth/callback dan /callback juga diterima), tempel di sini.
<span id="agy-callback-port">Port callback terdeteksi dari URL yang ditempel.</span>
URL tidak disimpan ke disk dan tidak dicatat ke log; callback diantre terenkripsi di memori proxy host maks 10 menit bila listener core belum siap.</div></div>
{PAGE_SCRIPT}"#
        ),
    )
}

/// Splash pindah akun: core lama dimatikan + ditunggu exit, core
/// profil tujuan spawn, UI refresh otomatis (flow satu klik ala
/// account manager, tanpa mengambil alih token).
pub fn switching_html(name: &str, needs_login: bool) -> String {
    let hint = if needs_login {
        r#"<div class="hint">Profil ini belum login. Layar login core akan
muncul: login Google di Chrome yang terbuka, lalu kembali ke
AgyHost dan klik Continue. Jangan tutup AgyHost selama login
berlangsung — callback login ditangani core yang sedang jalan.</div>"#
    } else {
        ""
    };
    page(
        "Rustivity (AgyHost)",
        &format!(
            r#"<h1>Rustivity</h1>
<div class="status" id="agy-status">Pindah ke {}…</div>
<div class="progress" id="agy-progress"><div id="agy-progress-bar"></div></div>
<div class="dots"><span></span><span></span><span></span></div>
{hint}"#,
            html_escape(name)
        ),
    )
}

/// JS memperbarui teks status splash/provision dari host.
pub fn set_status_js(status: &str) -> String {
    let escaped = status
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ");
    format!(
        "(function(){{var el=document.getElementById('agy-status'); if(el){{el.textContent=\"{escaped}\";}}}})();"
    )
}

/// JS memperbarui progress bar unduhan (0-100) + teks status.
pub fn set_progress_js(percent: f32, status: &str) -> String {
    let pct = percent.clamp(0.0, 100.0);
    format!(
        "(function(){{var w=document.getElementById('agy-progress'); if(w){{w.style.display='block';}}         var b=document.getElementById('agy-progress-bar'); if(b){{b.style.width='{pct:.1}%';}}}})();         {}",
        set_status_js(status)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Profile, DEFAULT_NAME, DEFAULT_SLUG};

    fn sample_cards() -> Vec<AccountCard> {
        vec![
            AccountCard {
                profile: Profile {
                    slug: DEFAULT_SLUG.into(),
                    name: DEFAULT_NAME.into(),
                    email: String::new(),
                    created_at: 0,
                    last_used_at: 0,
                },
                is_current: false,
                is_last: false,
                login: LoginStatus::LoggedIn,
                duplicate_email: false,
            },
            AccountCard {
                profile: Profile {
                    slug: "akun-kedua".into(),
                    name: "Akun <Kedua>".into(),
                    email: "kedua@example.com".into(),
                    created_at: 1,
                    last_used_at: 2,
                },
                is_current: true,
                is_last: true,
                login: LoginStatus::NotLoggedIn,
                duplicate_email: true,
            },
        ]
    }

    #[test]
    fn splash_is_fire_red_and_indonesian() {
        let html = splash_html();
        assert!(html.contains("#d62828") || html.contains("#f77f00"));
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("Menyalakan core"));
        assert!(html.contains("Rustivity"));
        assert!(html.contains(HOST_VERSION));
    }

    #[test]
    fn error_page_escapes_message() {
        let html = error_html("<script>alert(1)</script>", r"C:\log\agy-host.log");
        assert!(!html.contains("<script>alert"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("Coba lagi"));
        assert!(html.contains("Ganti akun"));
    }

    #[test]
    fn provision_page_has_download_button() {
        let html = provision_html(&[r"C:\x\language_server.exe".into()], r"C:\log\a.log");
        assert!(html.contains("Download core resmi"));
        assert!(html.contains("provision:download"));
        assert!(html.contains("antigravity.google"));
        assert!(html.contains("Google LLC"));
    }

    #[test]
    fn picker_lists_profiles_safely() {
        let html = picker_html(&sample_cards(), None);
        assert!(html.contains("profile:select:default"));
        assert!(html.contains("profile:select:akun-kedua"));
        assert!(html.contains("Akun &lt;Kedua&gt;"));
        assert!(html.contains("profile:delete:"));
        assert!(html.contains("Tambah akun"));
        assert!(html.contains("Tambah akun Google (auto OAuth)"));
        // Kartu akun: badge aktif/terakhir + status login + tombol.
        assert!(html.contains("Aktif"));
        assert!(html.contains("Terakhir dipakai"));
        assert!(html.contains("Sudah login"));
        assert!(html.contains("Belum login"));
        assert!(html.contains("Email sama dengan akun lain"));
        assert!(html.contains("Export token"));
        assert!(html.contains("Export semua token"));
        assert!(html.contains("max-width: 560px"));
        assert!(html.contains("flex-wrap: wrap"));
        assert!(html.contains("white-space: nowrap"));
        assert!(html.contains("@media (max-width: 560px)"));
        assert!(html.contains("Tempel URL callback localhost"));
        assert!(html.contains("Kirim callback"));
        assert!(html.contains("auth:callback:"));
        assert!(html.contains("margin: auto"));
        assert!(html.contains(">Masuk</button>"));
        assert!(html.contains(">Switch</button>"));
        assert!(html.contains("Tambah akun Google (auto OAuth)"));
        // Default tidak punya tombol hapus: hanya satu tombol hapus.
        assert_eq!(html.matches("__agyHostPage.delProfile(").count(), 1);
        // Namespace anti-bentrok (bug LOQ v0.2.5): tidak ada deklarasi
        // global generik yang membunuh script halaman.
        assert!(html.contains("window.__agyHostPage"));
        assert!(html.contains("__agyHostPage.addProfile()"));
        assert!(html.contains("__agyHostPage.ipc('profile:select:default')"));
        assert!(!html.contains("function ipc("));
        assert!(!html.contains("function addProfile("));
        assert!(!html.contains("onclick=\"ipc("));
        assert!(!html.contains("onclick=\"addProfile()\""));
    }

    #[test]
    fn picker_oauth_status_port_countdown_cancel() {
        let html = picker_html_oauth(
            &sample_cards(),
            None,
            Some(OAuthStatus {
                port: 2097,
                remaining_secs: 600,
            }),
        );
        assert!(html.contains("127.0.0.1:2097/callback"));
        assert!(html.contains("agy-oauth-countdown"));
        assert!(html.contains("10:00"));
        assert!(html.contains("profile:cancel-google"));
        assert!(html.contains("bukan core"));
    }

    #[test]
    fn switching_splash_names_target_and_login_hint() {
        let html = switching_html("Akun <Kedua>", true);
        assert!(html.contains("Pindah ke Akun &lt;Kedua&gt;"));
        assert!(html.contains("login Google di Chrome"));
        assert!(html.contains("Continue"));
        let html = switching_html("Akun utama", false);
        assert!(html.contains("Pindah ke Akun utama"));
        assert!(!html.contains("belum login"));
    }
}

fn js_escape(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// JS banner update (kanan bawah, gaya splash). Dibuat dinamis supaya
/// bisa tampil di splash, pemilih profil, maupun di atas UI core.
/// Tombol: Update sekarang (ipc update:now), Nanti (update:dismiss).
pub fn show_update_banner_js(version: &str, verified: bool) -> String {
    // verified=false: cek update lewat fallback tanpa digest API.
    // Banner mengarahkan ke halaman Releases, bukan install otomatis
    // tanpa verifikasi SHA-256.
    let (text, button, ipc, busy) = if verified {
        (
            format!("AgyHost v{version} tersedia."),
            "Update sekarang",
            "update:now",
            "Mengunduh…",
        )
    } else {
        (
            format!(
                "AgyHost v{version} tersedia. Digest verifikasi tidak                  tersedia dari jalur fallback, jadi update otomatis                  tidak dipasang. Download manual dari halaman Releases."
            ),
            "Buka halaman Releases",
            "update:openReleases",
            "Membuka…",
        )
    };
    format!(
        r#"(function(){{
  // Sudah di-dismiss user di halaman ini: jangan hidupkan lagi
  // (timer berkala host tidak boleh menimpa pilihan user).
  if(window.__agyUpdateDismissed==='{version}'){{return;}}
  var old=document.getElementById('agy-update-banner');
  if(old){{return;}}
  var d=document.createElement('div');
  d.id='agy-update-banner';
  // Banner kecil pojok kanan bawah saja, BUKAN overlay full-screen:
  // pointer-events hanya di banner itu sendiri, halaman di
  // bawahnya tetap bisa diklik/drag (bug LOQ v0.3.4).
  d.style.cssText='position:fixed;right:18px;bottom:52px;z-index:2147483647;'
    +'background:#2b0306;color:#fff5f0;border:1px solid rgba(255,140,90,.5);border-radius:14px;'
    +'padding:14px 16px;font-family:"Segoe UI",system-ui,sans-serif;font-size:13.5px;'
    +'box-shadow:0 8px 28px rgba(0,0,0,.55);max-width:340px;text-align:left;pointer-events:auto';
  d.innerHTML='<button id="agy-update-close" title="Tutup" style="float:right;background:transparent;'
    +'color:#ffd9c9;border:0;font-size:16px;line-height:1;cursor:pointer;padding:0 0 6px 10px">&times;</button>'
    +'<div id="agy-update-text" style="margin-bottom:10px;line-height:1.45">'
    +'{text}</div>'
    +'<button id="agy-update-now" style="background:#f77f00;color:#2b0306;border:0;'
    +'border-radius:999px;padding:7px 16px;font-weight:600;cursor:pointer;margin-right:8px">'
    +'{button}</button>'
    +'<button id="agy-update-later" style="background:rgba(109,8,16,.8);color:#fff5f0;'
    +'border:1px solid rgba(255,140,90,.5);border-radius:999px;padding:7px 16px;cursor:pointer">Nanti</button>';
  document.body.appendChild(d);
  function agyIpc(m){{try{{window.ipc.postMessage(m)}}catch(e){{}}}}
  function dismiss(){{
    // Elemen DIHAPUS total (bukan display:none) + flag per versi,
    // jadi tidak ada layer sisa yang menelan klik/drag dan banner
    // tidak muncul lagi berkala di sesi/halaman yang sama.
    window.__agyUpdateDismissed='{version}';
    d.remove();
    agyIpc('update:dismiss');
  }}
  document.getElementById('agy-update-now').onclick=function(){{
    this.disabled=true;this.textContent='{busy}';
    document.getElementById('agy-update-later').style.display='none';
    agyIpc('{ipc}');
  }};
  document.getElementById('agy-update-later').onclick=dismiss;
  document.getElementById('agy-update-close').onclick=dismiss;
}})();"#,
        version = js_escape(version),
        text = js_escape(&text),
        button = button,
        ipc = ipc,
        busy = busy
    )
}

/// JS memperbarui teks banner selama update berjalan (progres %).
/// Banner yang sudah ditutup user tidak dihidupkan lagi.
pub fn set_update_status_js(status: &str) -> String {
    format!(
        "(function(){{var el=document.getElementById('agy-update-text'); if(el){{el.textContent=\"{}\";}}}})();",
        js_escape(status)
    )
}

/// JS banner mode error: teks error + tombol buka halaman Releases.
/// Selalu bisa ditutup (Tutup/X menghapus elemen total).
pub fn show_update_error_js(message: &str) -> String {
    format!(
        r#"(function(){{
  var d=document.getElementById('agy-update-banner');
  if(!d){{
    d=document.createElement('div');
    d.id='agy-update-banner';
    d.style.cssText='position:fixed;right:18px;bottom:52px;z-index:2147483647;'
      +'background:#2b0306;color:#fff5f0;border:1px solid rgba(255,140,90,.5);border-radius:14px;'
      +'padding:14px 16px;font-family:"Segoe UI",system-ui,sans-serif;font-size:13.5px;'
      +'box-shadow:0 8px 28px rgba(0,0,0,.55);max-width:340px;text-align:left;pointer-events:auto';
    document.body.appendChild(d);
  }}
  d.style.display='block';
  d.innerHTML='<button id="agy-update-x" title="Tutup" style="float:right;background:transparent;'
    +'color:#ffd9c9;border:0;font-size:16px;line-height:1;cursor:pointer;padding:0 0 6px 10px">&times;</button>'
    +'<div style="margin-bottom:10px;line-height:1.45;white-space:pre-wrap"></div>'
    +'<button id="agy-update-open" style="background:#f77f00;color:#2b0306;border:0;'
    +'border-radius:999px;padding:7px 16px;font-weight:600;cursor:pointer;margin-right:8px">'
    +'Buka halaman Releases</button>'
    +'<button id="agy-update-close" style="background:rgba(109,8,16,.8);color:#fff5f0;'
    +'border:1px solid rgba(255,140,90,.5);border-radius:999px;padding:7px 16px;cursor:pointer">Tutup</button>';
  d.children[1].textContent="{message}";
  function agyIpc(m){{try{{window.ipc.postMessage(m)}}catch(e){{}}}}
  function dismiss(){{window.__agyUpdateDismissed='error';d.remove();agyIpc('update:dismiss');}}
  document.getElementById('agy-update-open').onclick=function(){{agyIpc('update:openReleases');}};
  document.getElementById('agy-update-close').onclick=dismiss;
  document.getElementById('agy-update-x').onclick=dismiss;
}})();"#,
        message = js_escape(message)
    )
}
#[cfg(test)]
mod update_banner_tests {
    use super::*;

    #[test]
    fn banner_js_has_actions_and_version() {
        let js = show_update_banner_js("0.2.1", true);
        assert!(js.contains("AgyHost v0.2.1 tersedia"));
        assert!(js.contains("Update sekarang"));
        assert!(js.contains("update:now"));
        assert!(js.contains("update:dismiss"));
        // Banner wajib bisa ditutup dan benar-benar hilang:
        // tombol Nanti + X, elemen di-remove, flag dismiss per versi
        // supaya timer berkala tidak menghidupkannya lagi.
        assert!(js.contains("agy-update-close"));
        assert!(js.contains("d.remove()"));
        assert!(js.contains("__agyUpdateDismissed"));
        assert!(!js.contains("display='none';agyIpc('update:dismiss')"));
        // Fallback tanpa digest: banner ke halaman Releases, bukan
        // install otomatis tanpa verifikasi.
        let fb = show_update_banner_js("0.4.0", false);
        assert!(fb.contains("Buka halaman Releases"));
        assert!(fb.contains("update:openReleases"));
        assert!(fb.contains("tidak dipasang"));
        assert!(!fb.contains("update:now"));
        let err = show_update_error_js("gagal \"x\"");
        assert!(err.contains("Buka halaman Releases"));
        assert!(err.contains("update:openReleases"));
        assert!(err.contains("d.remove()"));
    }
    #[test]
    fn picker_callback_proxy_status_countdown() {
        let html = picker_html_full(
            &[],
            None,
            None,
            Some(CallbackProxyStatus {
                listener_port: Some(64623),
                target_port: Some(64623),
                remaining_secs: 600,
                pending: true,
                delivered: false,
            }),
        );
        assert!(html.contains("Callback proxy Rustivity hidup"));
        assert!(html.contains("127.0.0.1:64623/callback"));
        assert!(html.contains("agy-callback-proxy-countdown"));
        assert!(html.contains("10:00"));
        assert!(html.contains("diantre terenkripsi di memori"));
    }
}
