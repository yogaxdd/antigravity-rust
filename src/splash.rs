//! Splash + halaman error inline bergaya Antigravity (latar gelap
//! #101010 seperti splash port Android, tiga titik loading), dibuat
//! sendiri di dalam binary — tanpa aset Google/Yhoanes dan tanpa file
//! eksternal. Splash tampil selama core spawn + probe skema, jadi
//! kesan pertama bukan flash putih / halaman error Edge.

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
    user-select: none; overflow: hidden;
  }
  .wrap { text-align: center; padding: 24px; max-width: 640px; }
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

pub fn splash_html() -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="id"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Antigravity</title><style>{STYLE}</style></head>
<body><div class="wrap">
{LOGO_SVG}
<h1>Antigravity</h1>
<div class="status" id="agy-status">Menyalakan core…</div>
<div class="dots"><span></span><span></span><span></span></div>
<div class="host">AgyHost Rust v0.1.1</div>
</div></body></html>"#
    )
}

pub fn error_html(message: &str, log_path: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="id"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Antigravity</title><style>{STYLE}</style></head>
<body><div class="wrap">
{LOGO_SVG}
<h1>Core gagal menyala</h1>
<div class="error-box">{}</div>
<div class="log-path">Log host: {}</div>
<button onclick="try{{window.ipc.postMessage('retry:')}}catch(e){{}}">Coba lagi</button>
<div class="host">AgyHost Rust v0.1.1</div>
</div></body></html>"#,
        html_escape(message),
        html_escape(log_path)
    )
}

/// JS untuk memperbarui teks status splash dari host.
pub fn set_status_js(status: &str) -> String {
    let escaped = status
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ");
    format!("var el=document.getElementById('agy-status'); if(el){{el.textContent=\"{escaped}\";}}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splash_is_dark_and_indonesian() {
        let html = splash_html();
        assert!(html.contains("#101010"));
        assert!(html.contains("Menyalakan core"));
        assert!(html.contains("Antigravity"));
    }

    #[test]
    fn error_page_escapes_message() {
        let html = error_html("<script>alert(1)</script>", r"C:\log\agy-host.log");
        assert!(!html.contains("<script>alert"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("Coba lagi"));
    }
}
