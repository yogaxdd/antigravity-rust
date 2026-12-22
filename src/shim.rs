//! Shim JS yang di-inject sebelum UI core jalan.
//!
//! Bentuk config mengikuti yang dipakai port Android
//! (`window.__APP_CONFIG__`, `__AG_ENDPOINTS__`, `__AG_CSRF__`, tema, mic),
//! disesuaikan untuk desktop Windows.
//!
//! Prinsip kejujuran shim: yang belum bisa diimplementasikan host Rust
//! harus no-op + log ke host, BUKAN pura-pura berhasil. Contohnya
//! `electronUpdater` UI core: update host AgyHost sendiri diurus
//! modul update (banner dari GitHub Releases), bukan bridge Electron
//! ini, jadi bridge-nya tetap menjawab jujur "bukan lewat sini".

pub struct ShimConfig {
    /// Csrf awal saja; tiap spawn core host membuat csrf baru dan shim
    /// membacanya dari query URL UI (`?csrf_token=...`), jadi nilai ini
    /// hanya fallback sebelum navigasi pertama.
    pub csrf_token: String,
    pub ide_version: String,
    pub home_dir: String,
    pub tmp_dir: String,
    pub app_data_dir: String,
}

fn json_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn json_string(raw: &str) -> String {
    format!("\"{}\"", json_escape(raw))
}

pub fn build_shim(config: &ShimConfig) -> String {
    // Port + skema TIDAK ditanam saat shim dibuat: splash tampil sebelum
    // core spawn, jadi port belum diketahui. Shim membacanya dari
    // location sendiri saat UI core dimuat — otomatis mengikuti hasil
    // probe skema (http/https) yang dipakai host untuk navigasi.
    let app_config = format!(
        concat!(
            "{{",
            "\"productName\":\"antigravity-app\",",
            "\"csrfToken\":__agyCsrf,",
            "\"appVersion\":{version},",
            "\"releaseChannel\":\"stable\",",
            "\"devMode\":false,",
            "\"enginePort\":__agyPort,",
            "\"engineBaseUrl\":__agyOrigin,",
            "\"filesDir\":__agyHome,",
            "\"home\":__agyHome,",
            "\"tmpDir\":{tmp},",
            "\"appDataDir\":__agyAppDataDir,",
            "\"runtimeDir\":__agyRuntimeDir,",
            "\"shizukuAvailable\":false,",
            "\"theme\":\"system\",",
            "\"locale\":\"en\",",
            "\"host\":\"agy-host-rust\",",
            "\"profileSlug\":__agyProfileSlug,",
            "\"profileName\":__agyProfileName,",
            "\"hostVersion\":\"",
            env!("CARGO_PKG_VERSION"),
            "\"}}"
        ),
        version = json_string(&config.ide_version),
        tmp = json_string(&config.tmp_dir),
    );
    let endpoints = "{\"core\":__agyOrigin,\"core_http\":__agyOrigin,\"enginePort\":__agyPort}";

    format!(
        r##"(function () {{
  "use strict";
  function ipc(message) {{
    try {{
      if (window.ipc && typeof window.ipc.postMessage === "function") {{
        window.ipc.postMessage(message);
      }}
    }} catch (e) {{ /* host tidak mendengar; abaikan */ }}
  }}
  function hostLog(message) {{ ipc("log:" + String(message)); }}
  var __agyOrigin = window.location.origin || "";
  var __agyPort = parseInt(window.location.port, 10) || 0;
  // Runtime per-spawn dari host lewat fragment URL (#agyhost=<json
  // ter-encode>): csrf baru + profil aktif + home profil. Fragment
  // tidak terkirim ke server; shim membersihkannya dari URL sebelum
  // script UI jalan. Fallback csrf dari query ?csrf_token=.
  var __agyRuntime = {{}};
  try {{
    var __agyHash = window.location.hash || "";
    if (__agyHash.indexOf("#agyhost=") === 0) {{
      __agyRuntime = JSON.parse(decodeURIComponent(__agyHash.slice(9))) || {{}};
      try {{
        window.history.replaceState(null, "",
          window.location.pathname + window.location.search);
      }} catch (e) {{ /* abaikan */ }}
    }}
  }} catch (e) {{ __agyRuntime = {{}}; }}
  var __agyCsrf = __agyRuntime.csrf || "";
  if (!__agyCsrf) {{
    try {{
      __agyCsrf = new URLSearchParams(window.location.search).get("csrf_token") || "";
    }} catch (e) {{ __agyCsrf = ""; }}
  }}
  if (!__agyCsrf) {{ __agyCsrf = {csrf}; }}
  var __agyProfileSlug = __agyRuntime.profileSlug || "default";
  var __agyProfileName = __agyRuntime.profileName || "Akun utama";
  var __agyHome = __agyRuntime.home || {home};
  var __agyAppDataDir = __agyRuntime.appDataDir || {appdata};
  var __agyRuntimeDir = __agyRuntime.runtimeDir || __agyHome;

  window.__APP_CONFIG__ = {app_config};
  window.__AG_ENDPOINTS__ = {endpoints};
  window.__AG_CSRF__ = __agyCsrf;
  window.__AG_LANG__ = "en";
  window.__AG_RESOLVED_LANG__ = "en";
  window.__AG_HOST_THEME__ = "system";
  try {{
    window.__AG_RESOLVED_THEME__ =
      window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches
        ? "dark" : "light";
  }} catch (e) {{ window.__AG_RESOLVED_THEME__ = "dark"; }}

  // Bridge host eksplisit. Semua fungsi di sini benar-benar bekerja,
  // kecuali yang ditandai no-op di komentarnya.
  window.__AGY_HOST__ = Object.freeze({{
    version: "{host_version}",
    profileSlug: __agyProfileSlug,
    profileName: __agyProfileName,
    switchAccount: function () {{ ipc("switchAccount:"); }},
    platform: "win32",
    openUrl: function (url) {{ ipc("openUrl:" + String(url || "")); }},
    log: hostLog,
    // Storage sinkron berbasis localStorage profil WebView2 host ini.
    // Persist antar-run selama folder data AgyHost tidak dihapus,
    // tapi TIDAK berbagi storage dengan Antigravity resmi (Electron).
    storage: Object.freeze({{
      getItem: function (key) {{
        try {{ return window.localStorage.getItem("agyhost:" + __agyProfileSlug + ":" + key); }}
        catch (e) {{ return null; }}
      }},
      setItem: function (key, value) {{
        try {{ window.localStorage.setItem("agyhost:" + __agyProfileSlug + ":" + key, String(value)); }}
        catch (e) {{ hostLog("storage setItem gagal: " + e); }}
      }},
      removeItem: function (key) {{
        try {{ window.localStorage.removeItem("agyhost:" + __agyProfileSlug + ":" + key); }}
        catch (e) {{ /* abaikan */ }}
      }}
    }})
  }});

  // Sebagian UI mencari "native storage bridge" saat init. Sediakan
  // bentuk sinkron di atas localStorage bila belum ada; jangan timpa
  // bridge asli bila core/UI sudah menyediakannya sendiri.
  if (!window.nativeStorage) {{
    window.nativeStorage = window.__AGY_HOST__.storage;
  }}

  // Update AgyHost sendiri diurus host lewat banner GitHub Releases,
  // bukan bridge Electron ini. Jawaban jujur: tidak ada update lewat
  // jalur ini; update core Antigravity tetap lewat installer resmi.
  if (!window.electronUpdater) {{
    var noUpdater = function (name) {{
      return function () {{
        hostLog("electronUpdater." + name + " dipanggil; update host lewat banner Releases, bridge ini no-op");
        return Promise.resolve({{ available: false, reason: "agy-host-rust-no-updater" }});
      }};
    }};
    window.electronUpdater = Object.freeze({{
      checkForUpdates: noUpdater("checkForUpdates"),
      downloadUpdate: noUpdater("downloadUpdate"),
      quitAndInstall: noUpdater("quitAndInstall"),
      onUpdateAvailable: function () {{
        hostLog("electronUpdater.onUpdateAvailable didaftarkan; tidak akan pernah dipanggil host");
        return function () {{}};
      }},
      onUpdateDownloaded: function () {{
        hostLog("electronUpdater.onUpdateDownloaded didaftarkan; tidak akan pernah dipanggil host");
        return function () {{}};
      }}
    }});
  }}

  // Mic: teruskan ke izin WebView2/Windows apa adanya, jangan klaim
  // "granted" sebelum user benar-benar mengizinkan.
  if (!window.desktopMic) {{
    window.desktopMic = Object.freeze({{
      getAccessStatus: function () {{
        if (navigator.permissions && navigator.permissions.query) {{
          return navigator.permissions.query({{ name: "microphone" }})
            .then(function (result) {{ return result.state; }})
            .catch(function () {{ return "prompt"; }});
        }}
        return Promise.resolve("prompt");
      }},
      requestAccess: function () {{
        if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {{
          hostLog("desktopMic.requestAccess: getUserMedia tidak tersedia di WebView2 ini");
          return Promise.resolve("denied");
        }}
        return navigator.mediaDevices.getUserMedia({{ audio: true }})
          .then(function (stream) {{
            stream.getTracks().forEach(function (track) {{ track.stop(); }});
            return "granted";
          }})
          .catch(function (err) {{
            hostLog("desktopMic.requestAccess ditolak: " + err);
            return "denied";
          }});
      }},
      openSystemPreferences: function () {{
        ipc("openSettings:mic");
        return Promise.resolve();
      }}
    }});
  }}

  // Teruskan error/warn UI ke log host supaya kegagalan bridge terlihat
  // di file log, bukan cuma di devtools yang mungkin tidak dibuka.
  ["error", "warn"].forEach(function (level) {{
    var original = console[level] ? console[level].bind(console) : null;
    console[level] = function () {{
      try {{
        var parts = [];
        for (var i = 0; i < arguments.length; i++) {{
          var arg = arguments[i];
          parts.push(arg && arg.stack ? String(arg.stack) : String(arg));
        }}
        hostLog("[ui console." + level + "] " + parts.join(" ").slice(0, 2000));
      }} catch (e) {{ /* abaikan */ }}
      if (original) {{ original.apply(null, arguments); }}
    }};
  }});

  // Fast switch account dari dalam UI core: Ctrl+Shift+A -> host
  // mematikan core bersih lalu menampilkan pemilih profil.
  try {{
    window.addEventListener("keydown", function (event) {{
      if (event.ctrlKey && event.shiftKey &&
          (event.key === "A" || event.key === "a")) {{
        event.preventDefault();
        ipc("switchAccount:");
      }}
    }}, true);
  }} catch (e) {{ /* abaikan */ }}

  hostLog("shim AgyHost terpasang (origin " + __agyOrigin +
          ", profil " + __agyProfileSlug + ")");
}})();
"##,
        app_config = app_config,
        endpoints = endpoints,
        csrf = json_string(&config.csrf_token),
        home = json_string(&config.home_dir),
        appdata = json_string(&config.app_data_dir),
        host_version = env!("CARGO_PKG_VERSION"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shim_contains_config_and_escapes_paths() {
        let shim = build_shim(&ShimConfig {
            csrf_token: "token-123".into(),
            ide_version: "2.42.1".into(),
            home_dir: r"C:\Users\Yoga".into(),
            tmp_dir: r"C:\Users\Yoga\AppData\Local\Temp".into(),
            app_data_dir: r"C:\Users\Yoga\.gemini\antigravity".into(),
        });
        assert!(shim.contains("window.__APP_CONFIG__"));
        assert!(shim.contains("window.location.port"));
        assert!(!shim.contains("https://127.0.0.1"));
        assert!(shim.contains(r"C:\\Users\\Yoga"));
        assert!(shim.contains("agy-host-rust-no-updater"));
        assert!(shim.contains("switchAccount:"));
        assert!(shim.contains("#agyhost="));
        // app_config wajib memakai nilai runtime per-spawn, bukan statis:
        // csrf lama di csrfToken membuat RPC UI ditolak (layar hitam).
        assert!(shim.contains("\"csrfToken\":__agyCsrf"));
        assert!(shim.contains("\"filesDir\":__agyHome"));
        assert!(shim.contains("\"home\":__agyHome"));
        assert!(shim.contains("\"appDataDir\":__agyAppDataDir"));
        assert!(shim.contains("\"runtimeDir\":__agyRuntimeDir"));
        assert!(!shim.contains("\"csrfToken\":\"token-123\""));
    }
}
