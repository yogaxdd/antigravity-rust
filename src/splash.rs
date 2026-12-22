//! Splash, pemilih profil, halaman provision, dan halaman error inline
//! bergaya Antigravity (latar gelap #101010 seperti splash port Android,
//! tiga titik loading), dibuat sendiri di dalam binary — tanpa aset
//! Google/Yhoanes dan tanpa file eksternal.

use crate::profile::{Profile, DEFAULT_SLUG};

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
    background: #101010; color: #e8eaed;
    font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
    display: flex; align-items: center; justify-content: center;
    user-select: none; overflow: auto;
  }
  .wrap { text-align: center; padding: 24px; max-width: 640px; width: 100%; }
  .logo { width: 84px; height: 84px; margin: 0 auto 20px; animation: float 3.2s ease-in-out infinite; }
  @keyframes float { 0%,100% { transform: translateY(0); } 50% { transform: translateY(-6px); } }
  h1 { font-size: 30px; font-weight: 500; letter-spacing: .2px; }
  .status { margin-top: 26px; color: #9aa0a6; font-size: 14px; min-height: 20px; }
  .dots { display: flex; gap: 6px; justify-content: center; margin-top: 14px; }
  .dots span {
    width: 7px; height: 7px; border-radius: 50%; background: #8ab4f8;
    animation: bounce 1.2s ease-in-out infinite;
  }
  .dots span:nth-child(2) { animation-delay: .15s; background: #c58af9; }
  .dots span:nth-child(3) { animation-delay: .3s; background: #f28b82; }
  @keyframes bounce { 0%,100% { transform: translateY(0); opacity: .45; } 50% { transform: translateY(-7px); opacity: 1; } }
  .host { margin-top: 34px; color: #5f6368; font-size: 12px; }
  .error-box {
    margin-top: 22px; text-align: left; background: #1b1b1b;
    border: 1px solid #333; border-radius: 12px; padding: 16px 18px;
    color: #dadce0; font-size: 13.5px; line-height: 1.55;
    white-space: pre-wrap; word-break: break-word; max-height: 42vh; overflow: auto;
  }
  .log-path { margin-top: 14px; color: #9aa0a6; font-size: 12.5px; word-break: break-all; }
  button {
    margin-top: 22px; background: #8ab4f8; color: #101010; border: 0;
    border-radius: 999px; padding: 10px 26px; font-size: 14px; font-weight: 600;
    cursor: pointer;
  }
  button:hover { background: #aecbfa; }
  button.secondary { background: #2a2a2a; color: #e8eaed; border: 1px solid #444; }
  button.secondary:hover { background: #383838; }
  .btn-row { display: flex; gap: 10px; justify-content: center; flex-wrap: wrap; }
  .profiles { margin: 26px auto 0; max-width: 420px; text-align: left; }
  .profile {
    display: flex; align-items: center; gap: 12px; width: 100%;
    background: #1b1b1b; border: 1px solid #333; border-radius: 14px;
    padding: 13px 16px; margin-top: 10px; cursor: pointer; color: #e8eaed;
    font-size: 15px; font-weight: 500; text-align: left;
  }
  .profile:hover { background: #242424; border-color: #8ab4f8; }
  .avatar {
    width: 36px; height: 36px; border-radius: 50%; flex: none;
    display: flex; align-items: center; justify-content: center;
    background: linear-gradient(135deg, #8ab4f8, #c58af9, #f28b82);
    color: #101010; font-weight: 700; font-size: 16px;
  }
  .profile .meta { flex: 1; min-width: 0; }
  .profile .name { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .profile .sub { color: #9aa0a6; font-size: 12px; margin-top: 2px; }
  .profile .del {
    background: none; border: 0; color: #9aa0a6; font-size: 13px;
    margin: 0; padding: 6px 8px; border-radius: 8px; font-weight: 500;
  }
  .profile .del:hover { color: #f28b82; background: #2a1b1b; }
  .add-row { display: flex; gap: 10px; max-width: 420px; margin: 16px auto 0; }
  .add-row input {
    flex: 1; background: #1b1b1b; border: 1px solid #333; border-radius: 999px;
    color: #e8eaed; padding: 10px 18px; font-size: 14px; outline: none;
  }
  .add-row input:focus { border-color: #8ab4f8; }
  .add-row button { margin-top: 0; }
  .hint { margin-top: 16px; color: #9aa0a6; font-size: 12.5px; line-height: 1.5; }
  .progress {
    margin: 22px auto 0; max-width: 420px; height: 8px; border-radius: 999px;
    background: #2a2a2a; overflow: hidden; display: none;
  }
  .progress > div {
    height: 100%; width: 0%; border-radius: 999px;
    background: linear-gradient(90deg, #8ab4f8, #c58af9, #f28b82);
    transition: width .3s ease;
  }
"#;

// Logo orbit + huruf A, digambar sendiri (bukan aset Google).
const LOGO_SVG: &str = r##"
<svg class="logo" viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#8ab4f8"/>
      <stop offset=".55" stop-color="#c58af9"/>
      <stop offset="1" stop-color="#f28b82"/>
    </linearGradient>
  </defs>
  <ellipse cx="50" cy="50" rx="44" ry="17" fill="none" stroke="url(#g)" stroke-width="3.5"
           transform="rotate(-24 50 50)" opacity=".9"/>
  <path d="M50 22 L72 76 L61 76 L50 46 L39 76 L28 76 Z" fill="#e8eaed"/>
  <circle cx="86" cy="30" r="5" fill="url(#g)"/>
</svg>
"##;

fn page(title: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="id"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title><style>{STYLE}</style></head>
<body><div class="wrap">
{LOGO_SVG}
{body}
<div class="host">AgyHost Rust v{HOST_VERSION} · Ctrl+Shift+A ganti akun</div>
</div></body></html>"#
    )
}

pub fn splash_html() -> String {
    page(
        "Antigravity",
        r#"<h1>Antigravity</h1>
<div class="status" id="agy-status">Menyalakan core…</div>
<div class="progress" id="agy-progress"><div id="agy-progress-bar"></div></div>
<div class="dots"><span></span><span></span><span></span></div>"#,
    )
}

pub fn error_html(message: &str, log_path: &str) -> String {
    page(
        "Antigravity",
        &format!(
            r#"<h1>Core gagal menyala</h1>
<div class="error-box">{}</div>
<div class="log-path">Log host: {}</div>
<div class="btn-row">
<button onclick="ipc('retry:')">Coba lagi</button>
<button class="secondary" onclick="ipc('switchAccount:')">Ganti akun</button>
</div>
<script>function ipc(m){{try{{window.ipc.postMessage(m)}}catch(e){{}}}}</script>"#,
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
        "Antigravity",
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
<button id="agy-download" onclick="startDownload()">Download core resmi</button>
<button class="secondary" onclick="ipc('provision:openDownloadPage')">Buka halaman download resmi</button>
<button class="secondary" onclick="ipc('retry:')">Coba lagi</button>
</div>
<div class="log-path">Log host: {}</div>
<script>
function ipc(m){{try{{window.ipc.postMessage(m)}}catch(e){{}}}}
function startDownload(){{
  var b=document.getElementById('agy-download');
  if(b){{b.disabled=true;b.textContent='Mengunduh…';}}
  ipc('provision:download');
}}
</script>"#,
            html_escape(&tried),
            html_escape(log_path)
        ),
    )
}

/// Pemilih profil fast switch. Klik profil = langsung start profil itu.
/// Tambah profil = login sekali di profil baru, token tersimpan oleh core
/// di home profil itu. Hapus hanya profil tambahan, dengan konfirmasi.
pub fn picker_html(profiles: &[Profile], last_slug: &str, notice: Option<&str>) -> String {
    let mut rows = String::new();
    for p in profiles {
        let initial = p
            .name
            .chars()
            .next()
            .unwrap_or('A')
            .to_uppercase()
            .to_string();
        let sub = if p.is_default() {
            "Login + data Antigravity resmi".to_string()
        } else if p.slug == last_slug {
            "Terakhir dipakai · data terpisah".to_string()
        } else {
            "Data + login terpisah".to_string()
        };
        let last_badge = if p.slug == last_slug && p.slug != DEFAULT_SLUG {
            ""
        } else if p.slug == last_slug {
            " · terakhir dipakai"
        } else {
            ""
        };
        let delete_btn = if p.is_default() {
            String::new()
        } else {
            format!(
                r#"<span class="del" title="Hapus profil" onclick="event.stopPropagation();delProfile('{slug}','{name_js}')">Hapus</span>"#,
                slug = html_escape(&p.slug),
                name_js = html_escape(&p.name.replace('\\', "\\\\").replace('\'', "\\'")),
            )
        };
        rows.push_str(&format!(
            r#"<div class="profile" onclick="ipc('profile:select:{slug}')">
<div class="avatar">{initial}</div>
<div class="meta"><div class="name">{name}</div>
<div class="sub">{sub}{last_badge}</div></div>
{delete_btn}</div>"#,
            slug = html_escape(&p.slug),
            initial = html_escape(&initial),
            name = html_escape(&p.name),
            sub = html_escape(&sub),
        ));
    }
    let notice_html = match notice {
        Some(msg) => format!(r#"<div class="error-box">{}</div>"#, html_escape(msg)),
        None => String::new(),
    };
    page(
        "Antigravity — pilih akun",
        &format!(
            r#"<h1>Pilih akun</h1>
<div class="status">Klik akun untuk langsung masuk. Token tiap akun
tersimpan oleh core di profilnya masing-masing.</div>
{notice_html}
<div class="profiles">{rows}</div>
<div class="add-row">
<input id="agy-new-profile" type="text" maxlength="60"
       placeholder="Nama akun baru, mis. Akun kedua"
       onkeydown="if(event.key==='Enter')addProfile()">
<button onclick="addProfile()">Tambah akun</button>
</div>
<div class="hint">Akun baru mulai dari nol: login sekali, lalu percakapan
dan setting-nya terpisah dari Akun utama.</div>
<script>
function ipc(m){{try{{window.ipc.postMessage(m)}}catch(e){{}}}}
function addProfile(){{
  var el=document.getElementById('agy-new-profile');
  var name=(el.value||'').trim();
  if(!name){{el.focus();return;}}
  ipc('profile:add:'+encodeURIComponent(name));
}}
function delProfile(slug,name){{
  if(confirm('Hapus profil "'+name+'"?\n\nToken login, percakapan, dan data profil ini akan dihapus permanen. Akun utama tidak terpengaruh.')){{
    ipc('profile:delete:'+slug);
  }}
}}
</script>"#
        ),
    )
}

/// JS memperbarui teks status splash/provision dari host.
pub fn set_status_js(status: &str) -> String {
    let escaped = status
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ");
    format!("var el=document.getElementById('agy-status'); if(el){{el.textContent=\"{escaped}\";}}")
}

/// JS memperbarui progress bar unduhan (0-100) + teks status.
pub fn set_progress_js(percent: f32, status: &str) -> String {
    let pct = percent.clamp(0.0, 100.0);
    format!(
        "var w=document.getElementById('agy-progress'); if(w){{w.style.display='block';}}\
         var b=document.getElementById('agy-progress-bar'); if(b){{b.style.width='{pct:.1}%';}}\
         {}",
        set_status_js(status)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::DEFAULT_NAME;

    fn sample_profiles() -> Vec<Profile> {
        vec![
            Profile {
                slug: DEFAULT_SLUG.into(),
                name: DEFAULT_NAME.into(),
                created_at: 0,
                last_used_at: 0,
            },
            Profile {
                slug: "akun-kedua".into(),
                name: "Akun <Kedua>".into(),
                created_at: 1,
                last_used_at: 2,
            },
        ]
    }

    #[test]
    fn splash_is_dark_and_indonesian() {
        let html = splash_html();
        assert!(html.contains("#101010"));
        assert!(html.contains("Menyalakan core"));
        assert!(html.contains("Antigravity"));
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
        let html = picker_html(&sample_profiles(), "akun-kedua", None);
        assert!(html.contains("profile:select:default"));
        assert!(html.contains("profile:select:akun-kedua"));
        assert!(html.contains("Akun &lt;Kedua&gt;"));
        assert!(html.contains("profile:delete:"));
        assert!(html.contains("Tambah akun"));
        // Default tidak punya tombol hapus: hanya satu delProfile.
        assert_eq!(html.matches("delProfile(").count(), 2); // definisi + 1 tombol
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
pub fn show_update_banner_js(version: &str) -> String {
    format!(
        r#"(function(){{
  var old=document.getElementById('agy-update-banner');
  if(old){{old.style.display='block';return;}}
  var d=document.createElement('div');
  d.id='agy-update-banner';
  d.style.cssText='position:fixed;right:18px;bottom:18px;z-index:2147483647;'
    +'background:#1b1b1b;color:#e8eaed;border:1px solid #444;border-radius:14px;'
    +'padding:14px 16px;font-family:"Segoe UI",system-ui,sans-serif;font-size:13.5px;'
    +'box-shadow:0 8px 28px rgba(0,0,0,.55);max-width:340px;text-align:left';
  d.innerHTML='<div id="agy-update-text" style="margin-bottom:10px;line-height:1.45">'
    +'AgyHost v{version} tersedia.</div>'
    +'<button id="agy-update-now" style="background:#8ab4f8;color:#101010;border:0;'
    +'border-radius:999px;padding:7px 16px;font-weight:600;cursor:pointer;margin-right:8px">'
    +'Update sekarang</button>'
    +'<button id="agy-update-later" style="background:#2a2a2a;color:#e8eaed;'
    +'border:1px solid #444;border-radius:999px;padding:7px 16px;cursor:pointer">Nanti</button>';
  document.body.appendChild(d);
  function ipc(m){{try{{window.ipc.postMessage(m)}}catch(e){{}}}}
  document.getElementById('agy-update-now').onclick=function(){{
    this.disabled=true;this.textContent='Mengunduh…';
    document.getElementById('agy-update-later').style.display='none';
    ipc('update:now');
  }};
  document.getElementById('agy-update-later').onclick=function(){{
    d.style.display='none';ipc('update:dismiss');
  }};
}})();"#,
        version = js_escape(version)
    )
}

/// JS memperbarui teks banner selama update berjalan (progres %).
pub fn set_update_status_js(status: &str) -> String {
    format!(
        "var el=document.getElementById('agy-update-text'); if(el){{el.textContent=\"{}\";}}",
        js_escape(status)
    )
}

/// JS banner mode error: teks error + tombol buka halaman Releases.
pub fn show_update_error_js(message: &str) -> String {
    format!(
        r#"(function(){{
  var d=document.getElementById('agy-update-banner');
  if(!d){{return;}}
  d.style.display='block';
  d.innerHTML='<div style="margin-bottom:10px;line-height:1.45;white-space:pre-wrap"></div>'
    +'<button id="agy-update-open" style="background:#8ab4f8;color:#101010;border:0;'
    +'border-radius:999px;padding:7px 16px;font-weight:600;cursor:pointer;margin-right:8px">'
    +'Buka halaman Releases</button>'
    +'<button id="agy-update-close" style="background:#2a2a2a;color:#e8eaed;'
    +'border:1px solid #444;border-radius:999px;padding:7px 16px;cursor:pointer">Tutup</button>';
  d.firstChild.textContent="{message}";
  function ipc(m){{try{{window.ipc.postMessage(m)}}catch(e){{}}}}
  document.getElementById('agy-update-open').onclick=function(){{ipc('update:openReleases');}};
  document.getElementById('agy-update-close').onclick=function(){{d.style.display='none';ipc('update:dismiss');}};
}})();"#,
        message = js_escape(message)
    )
}
#[cfg(test)]
mod update_banner_tests {
    use super::*;

    #[test]
    fn banner_js_has_actions_and_version() {
        let js = show_update_banner_js("0.2.1");
        assert!(js.contains("AgyHost v0.2.1 tersedia"));
        assert!(js.contains("Update sekarang"));
        assert!(js.contains("update:now"));
        assert!(js.contains("update:dismiss"));
        let err = show_update_error_js("gagal \"x\"");
        assert!(err.contains("Buka halaman Releases"));
        assert!(err.contains("update:openReleases"));
    }
}
