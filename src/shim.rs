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
    /// true = jendela frameless + tombol jendela overlay sebaris menu
    /// UI core (v0.2.6); false = title bar Windows bawaan, tanpa overlay.
    pub integrated_titlebar: bool,
    /// Zoom awal persen (50–200) dari settings host; host menerapkan
    /// zoom WebView2 native, shim hanya menampilkan indikator +
    /// menjawab electronNative.getZoomLevel.
    pub zoom_percent: u32,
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

  // ---- Devlog overlay (v0.2.4) ----
  // Panel log kecil di pojok bawah supaya kegagalan UI (layar hitam,
  // RPC ditolak, crash JS) kelihatan user tanpa buka devtools/file
  // log. Semua baris juga diteruskan ke log host via ipc.
  var __agyDevlogLines = [];
  var __agyDevlogPanel = null;
  var __agyDevlogPre = null;
  function __agyDevlogRender() {{
    if (__agyDevlogPre) {{
      __agyDevlogPre.textContent = __agyDevlogLines.join("\n");
      __agyDevlogPre.scrollTop = __agyDevlogPre.scrollHeight;
    }}
  }}
  function devlog(level, message) {{
    var line = new Date().toISOString().slice(11, 19) + " [" + level + "] " +
      String(message).slice(0, 2000);
    __agyDevlogLines.push(line);
    if (__agyDevlogLines.length > 200) {{ __agyDevlogLines.shift(); }}
    __agyDevlogRender();
    hostLog("[devlog] " + line.slice(0, 2000));
  }}
  function __agyDevlogToggle() {{
    if (!__agyDevlogPanel) {{ return; }}
    var show = __agyDevlogPanel.style.display === "none";
    __agyDevlogPanel.style.display = show ? "flex" : "none";
    if (show) {{ __agyDevlogRender(); }}
  }}
  function __agyDevlogInstall() {{
    if (!document.body || document.getElementById("agyhost-devlog-btn")) {{ return; }}
    var btn = document.createElement("button");
    btn.id = "agyhost-devlog-btn";
    btn.textContent = "devlog";
    btn.title = "Devlog AgyHost (Ctrl+Shift+L)";
    btn.style.cssText = "position:fixed;right:10px;bottom:10px;z-index:2147483647;" +
      "background:rgba(20,20,20,.85);color:#9ecbff;border:1px solid #444;" +
      "border-radius:6px;padding:3px 10px;font:12px monospace;cursor:pointer;" +
      "pointer-events:auto;opacity:.75";
    btn.addEventListener("click", __agyDevlogToggle);
    var panel = document.createElement("div");
    panel.id = "agyhost-devlog-panel";
    panel.style.cssText = "position:fixed;right:10px;bottom:42px;z-index:2147483647;" +
      "width:min(640px,92vw);height:min(360px,60vh);display:none;flex-direction:column;" +
      "background:rgba(10,10,12,.96);border:1px solid #444;border-radius:8px;" +
      "pointer-events:auto;box-shadow:0 8px 32px rgba(0,0,0,.6)";
    var bar = document.createElement("div");
    bar.style.cssText = "display:flex;gap:8px;align-items:center;padding:6px 10px;" +
      "border-bottom:1px solid #333;color:#ccc;font:12px monospace";
    var title = document.createElement("span");
    title.textContent = "devlog AgyHost";
    title.style.flex = "1";
    var copy = document.createElement("button");
    copy.textContent = "Salin";
    copy.style.cssText = "background:#222;color:#9ecbff;border:1px solid #444;" +
      "border-radius:5px;padding:2px 10px;font:12px monospace;cursor:pointer";
    copy.addEventListener("click", function () {{
      var text = __agyDevlogLines.join("\n");
      function done() {{ copy.textContent = "Tersalin"; setTimeout(function () {{ copy.textContent = "Salin"; }}, 1500); }}
      if (navigator.clipboard && navigator.clipboard.writeText) {{
        navigator.clipboard.writeText(text).then(done, function () {{}});
      }} else {{
        var ta = document.createElement("textarea");
        ta.value = text; document.body.appendChild(ta); ta.select();
        try {{ document.execCommand("copy"); done(); }} catch (e) {{}}
        ta.remove();
      }}
    }});
    var close = document.createElement("button");
    close.textContent = "Tutup";
    close.style.cssText = copy.style.cssText;
    close.addEventListener("click", __agyDevlogToggle);
    bar.appendChild(title); bar.appendChild(copy); bar.appendChild(close);
    var pre = document.createElement("pre");
    pre.style.cssText = "flex:1;overflow:auto;margin:0;padding:8px 10px;" +
      "color:#d6deeb;font:11px/1.5 monospace;white-space:pre-wrap;word-break:break-word";
    panel.appendChild(bar); panel.appendChild(pre);
    document.body.appendChild(btn);
    document.body.appendChild(panel);
    __agyDevlogPanel = panel;
    __agyDevlogPre = pre;
    __agyDevlogRender();
  }}
  if (document.readyState === "loading") {{
    document.addEventListener("DOMContentLoaded", __agyDevlogInstall);
  }} else {{ __agyDevlogInstall(); }}
  window.addEventListener("keydown", function (event) {{
    if (event.ctrlKey && event.shiftKey && (event.key === "L" || event.key === "l")) {{
      event.preventDefault();
      __agyDevlogInstall();
      __agyDevlogToggle();
    }}
  }}, true);

  // Tangkap console semua level ke devlog + log host.
  ["log", "info", "warn", "error", "debug"].forEach(function (level) {{
    var original = console[level] ? console[level].bind(console) : null;
    console[level] = function () {{
      try {{
        var parts = [];
        for (var i = 0; i < arguments.length; i++) {{
          var arg = arguments[i];
          parts.push(arg && arg.stack ? String(arg.stack) : String(arg));
        }}
        devlog("console." + level, parts.join(" "));
      }} catch (e) {{ /* abaikan */ }}
      if (original) {{ original.apply(null, arguments); }}
    }};
  }});
  window.addEventListener("error", function (event) {{
    devlog("onerror", (event.message || "error") + " @ " +
      (event.filename || "?") + ":" + (event.lineno || "?") + ":" + (event.colno || "?") +
      (event.error && event.error.stack ? "\n" + event.error.stack : ""));
  }});
  window.addEventListener("unhandledrejection", function (event) {{
    var reason = event.reason;
    devlog("unhandledrejection",
      reason && reason.stack ? String(reason.stack) : String(reason));
  }});

  // Fetch/XHR: catat method + path + status untuk non-2xx dan gagal
  // jaringan saja. Query/header/body/token tidak pernah dicatat.
  function __agyPathOnly(url) {{
    try {{ return new URL(String(url), window.location.href).pathname; }}
    catch (e) {{ return String(url).split("?")[0]; }}
  }}
  if (window.fetch) {{
    var __agyFetch = window.fetch.bind(window);
    window.fetch = function (input, init) {{
      var method = (init && init.method) ||
        (input && input.method) || "GET";
      var url = (input && input.url) || input;
      return __agyFetch(input, init).then(function (response) {{
        if (!response.ok) {{
          devlog("fetch", method + " " + __agyPathOnly(url) + " -> " + response.status);
        }}
        return response;
      }}, function (err) {{
        devlog("fetch-gagal", method + " " + __agyPathOnly(url) + " -> " + err);
        throw err;
      }});
    }};
  }}
  if (window.XMLHttpRequest) {{
    var __agyXhrOpen = XMLHttpRequest.prototype.open;
    var __agyXhrSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function (method, url) {{
      this.__agyMethod = method;
      this.__agyUrl = url;
      return __agyXhrOpen.apply(this, arguments);
    }};
    XMLHttpRequest.prototype.send = function () {{
      var xhr = this;
      xhr.addEventListener("loadend", function () {{
        if (xhr.status < 200 || xhr.status >= 300) {{
          devlog("xhr", (xhr.__agyMethod || "GET") + " " +
            __agyPathOnly(xhr.__agyUrl || "") + " -> " + xhr.status);
        }}
      }});
      return __agyXhrSend.apply(this, arguments);
    }};
  }}

  document.addEventListener("DOMContentLoaded", function () {{
    devlog("dom", "DOMContentLoaded, body child=" +
      (document.body ? document.body.childElementCount : -1));
  }});
  window.addEventListener("load", function () {{
    devlog("dom", "window load, body child=" +
      (document.body ? document.body.childElementCount : -1));
  }});
  // 5 detik sesudah shim: UI terisi atau masih kosong? Ini yang
  // membedakan UI crash (kosong + onerror) vs RPC gagal (fetch/xhr
  // non-2xx) vs UI jalan tapi lambat.
  setTimeout(function () {{
    var body = document.body;
    devlog("cek-ui-5dtk", "body child=" + (body ? body.childElementCount : -1) +
      ", teks=" + (body ? (body.innerText || "").trim().length : -1) + " char" +
      ", root=" + (document.getElementById("root") ? "ada" : "tidak ada"));
  }}, 5000);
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


  // ---- Storage persisten host (v0.3.0) ----
  // Dulu nativeStorage berbasis localStorage WebView2, tapi origin UI
  // http://127.0.0.1:<port acak> berubah tiap spawn core, jadi flag
  // onboarding selesai hilang dan modal "One last thing…" muncul
  // tiap buka. Sekarang items disimpan HOST di
  // %LOCALAPPDATA%\AgyHost\storage\<slug>.json: snapshot disuntik
  // lewat fragment runtime (atau evaluate_script bila besar, getItems
  // menunggu), updateItems mengirim changes via ipc
  // storage:update:<slug>:<json ter-encode> dan host merge atomik.
  var __agyStorageItems = {{}};
  var __agySyncItems = {{}};
  var __agyStorageDirty = {{}};
  var __agyStorageCallbacks = [];
  var __agyStorageReady = false;
  var __agyStorageWaiters = [];
  // Origin opaque (splash/pemilih inline about:blank, origin=null):
  // menyentuh window.localStorage melempar SecurityError (devlog LOQ
  // v0.3.4). Mirror/migrasi localStorage HANYA di origin loopback
  // core; di halaman inline jangan sentuh localStorage/Storage
  // sama sekali supaya script pemilih akun tidak ikut mati.
  var __agyIsCoreOrigin = (function () {{
    try {{
      var loc = window.location;
      return (loc.protocol === "http:" || loc.protocol === "https:") &&
        (loc.hostname === "127.0.0.1" || loc.hostname === "localhost") &&
        !!loc.port;
    }} catch (e) {{ return false; }}
  }})();
  function __agySafeLocalStorage() {{
    if (!__agyIsCoreOrigin) {{ return null; }}
    try {{ return window.localStorage || null; }} catch (e) {{ return null; }}
  }}
  function __agyStorageClone(items) {{
    try {{ return JSON.parse(JSON.stringify(items || {{}})); }}
    catch (e) {{ return {{}}; }}
  }}
  function __agyStorageSend(kind, changes) {{
    try {{
      ipc("storage:" + kind + ":" + __agyProfileSlug + ":" +
        encodeURIComponent(JSON.stringify(changes || {{}})));
    }} catch (e) {{ devlog("nativeStorage", "kirim update ke host gagal: " + e); }}
  }}
  function __agyStorageApplyLocal(changes) {{
    Object.keys(changes || {{}}).forEach(function (key) {{
      __agyStorageDirty[key] = true;
      if (changes[key] === null) {{ delete __agyStorageItems[key]; }}
      else {{ __agyStorageItems[key] = changes[key]; }}
    }});
  }}
  function __agyStorageMigrateLocal() {{
    // Migrasi sekali dari localStorage lama (origin saat ini saja;
    // origin port lama memang sudah tidak terbaca — itulah bug-nya).
    // Hanya bila snapshot host kosong, supaya tidak menimpa data baru.
    try {{
      var __agyLs = __agySafeLocalStorage();
      if (!__agyLs) {{ return; }}
      if (Object.keys(__agyStorageItems).length === 0) {{
        var raw = __agyLs.getItem(
          "agyhost:nativeStorage:" + __agyProfileSlug);
        var parsed = raw ? JSON.parse(raw) : null;
        if (parsed && typeof parsed === "object" &&
            Object.keys(parsed).length > 0) {{
          __agyStorageApplyLocal(parsed);
          __agyStorageSend("update", parsed);
          devlog("nativeStorage", "migrasi " + Object.keys(parsed).length +
            " item dari localStorage lama ke storage host");
        }}
      }}
      if (Object.keys(__agySyncItems).length === 0) {{
        var prefix = "agyhost:" + __agyProfileSlug + ":";
        var migrated = {{}};
        for (var i = 0; i < __agyLs.length; i++) {{
          var key = __agyLs.key(i);
          if (key && key.indexOf(prefix) === 0) {{
            migrated[key.slice(prefix.length)] = __agyLs.getItem(key);
          }}
        }}
        if (Object.keys(migrated).length > 0) {{
          Object.keys(migrated).forEach(function (k) {{
            __agySyncItems[k] = migrated[k];
          }});
          __agyStorageSend("sync", migrated);
          devlog("nativeStorage", "migrasi " + Object.keys(migrated).length +
            " item storage sinkron lama ke storage host");
        }}
      }}
    }} catch (e) {{ devlog("nativeStorage", "migrasi localStorage gagal: " + e); }}
  }}
  // Mirror localStorage UI -> storage host (v0.3.2). Modal
  // onboarding masih muncul sesudah nativeStorage persisten
  // (v0.3.0), jadi flag-nya kemungkinan ditulis UI langsung ke
  // localStorage origin-bound (port acak core), bukan
  // nativeStorage. Semua kunci localStorage kini dimirror ke
  // storage sinkron host dengan prefix "__ls__:" dan di-restore
  // ke localStorage origin saat ini SEBELUM script UI jalan
  // (shim = initialization script). Kunci internal agyhost:
  // dikecualikan. Nilai tidak pernah masuk devlog, hanya nama kunci.
  var __agyLsRestoring = false;
  var __agyLsWritten = {{}};
  // Kunci state project/workspace/conversation tidak boleh ikut
  // terhapus mirror saat UI memanggil localStorage.clear()
  // (anti-wipe v0.3.5: Projects hilang sesudah update). Hapus
  // eksplisit per kunci (removeItem) tetap dimirror apa adanya.
  function __agyLsProtected(key) {{
    return /project|workspace|conversation|recent/i.test(String(key));
  }}
  function __agyLsMirror(key, value) {{
    if (__agyLsRestoring || !key || key.indexOf("agyhost:") === 0) {{ return; }}
    var changes = {{}};
    changes["__ls__:" + key] = value;
    __agySyncItems["__ls__:" + key] = value;
    __agyStorageSend("sync", changes);
    devlog("localStorage-mirror", "kunci " + key +
      (value === null ? " dihapus" : " disimpan ke host"));
  }}
  function __agyLsRestore() {{
    try {{
      var __agyLs = __agySafeLocalStorage();
      if (!__agyLs) {{ return; }}
      __agyLsRestoring = true;
      var restored = [];
      Object.keys(__agySyncItems).forEach(function (key) {{
        if (key.indexOf("__ls__:") === 0 && __agySyncItems[key] !== null) {{
          var lsKey = key.slice(7);
          // Kunci yang sudah ditulis UI sesi ini menang; restore
          // tidak menimpa nilai baru dengan snapshot lama.
          if (__agyLsWritten[lsKey]) {{ return; }}
          if (__agyLs.getItem(lsKey) !== String(__agySyncItems[key])) {{
            __agyLs.setItem(lsKey, String(__agySyncItems[key]));
            restored.push(lsKey);
          }}
        }}
      }});
      __agyLsRestoring = false;
      if (restored.length > 0) {{
        devlog("localStorage-mirror", "restore " + restored.length +
          " kunci dari host: " + restored.slice(0, 20).join(", "));
      }}
      // Kunci localStorage yang sudah ada tapi belum termirror
      // (mis. ditulis sebelum mirror ada): kirim ke host sekali.
      var captured = {{}};
      for (var i = 0; i < __agyLs.length; i++) {{
        var key = __agyLs.key(i);
        if (key && key.indexOf("agyhost:") !== 0 &&
            (!Object.prototype.hasOwnProperty.call(__agySyncItems, "__ls__:" + key) ||
             (__agyLsWritten[key] &&
              String(__agySyncItems["__ls__:" + key]) !==
                __agyLs.getItem(key)))) {{
          captured["__ls__:" + key] = __agyLs.getItem(key);
        }}
      }}
      if (Object.keys(captured).length > 0) {{
        Object.keys(captured).forEach(function (k) {{
          __agySyncItems[k] = captured[k];
        }});
        __agyStorageSend("sync", captured);
        devlog("localStorage-mirror", "tangkap " +
          Object.keys(captured).length + " kunci localStorage lama ke host: " +
          Object.keys(captured).map(function (k) {{ return k.slice(7); }})
            .slice(0, 20).join(", "));
      }}
    }} catch (e) {{
      __agyLsRestoring = false;
      devlog("localStorage-mirror", "restore gagal: " + e);
    }}
  }}
  try {{
    var __agyLsPatch = __agySafeLocalStorage();
    if (__agyLsPatch && window.Storage) {{
      var __agyLsSet = Storage.prototype.setItem;
      var __agyLsRemove = Storage.prototype.removeItem;
      var __agyLsClear = Storage.prototype.clear;
      Storage.prototype.setItem = function (key, value) {{
        __agyLsSet.call(this, key, value);
        if (this === __agyLsPatch) {{
          if (!__agyLsRestoring) {{ __agyLsWritten[String(key)] = true; }}
          __agyLsMirror(String(key), String(value));
        }}
      }};
      Storage.prototype.removeItem = function (key) {{
        __agyLsRemove.call(this, key);
        if (this === __agyLsPatch) {{
          __agyLsMirror(String(key), null);
        }}
      }};
      Storage.prototype.clear = function () {{
        var keys = [];
        if (this === __agyLsPatch) {{
          for (var i = 0; i < this.length; i++) {{ keys.push(this.key(i)); }}
        }}
        __agyLsClear.call(this);
        // Mirror hapus hanya kunci yang memang ada sebelum clear,
        // dan kunci project/workspace dilindungi: clear massal UI
        // (mis. sesudah update) tidak boleh menghapus state itu
        // dari storage host.
        var skipped = [];
        keys.forEach(function (key) {{
          if (__agyLsProtected(key)) {{ skipped.push(String(key)); return; }}
          __agyLsMirror(String(key), null);
        }});
        if (skipped.length > 0) {{
          devlog("localStorage-mirror", "clear: " + skipped.length +
            " kunci project/workspace dilindungi dari mirror hapus: " +
            skipped.slice(0, 20).join(", "));
        }}
      }};
    }}
  }} catch (e) {{ devlog("localStorage-mirror", "patch Storage gagal: " + e); }}
  function __agyStorageSetSnapshot(items, syncItems) {{
    // Snapshot host masuk di BAWAH perubahan lokal yang sudah terjadi
    // sebelum snapshot tiba (kunci dirty menang).
    var snapshot = __agyStorageClone(items);
    Object.keys(snapshot).forEach(function (key) {{
      if (!__agyStorageDirty[key]) {{ __agyStorageItems[key] = snapshot[key]; }}
    }});
    var syncSnapshot = __agyStorageClone(syncItems);
    Object.keys(syncSnapshot).forEach(function (key) {{
      if (!Object.prototype.hasOwnProperty.call(__agySyncItems, key)) {{
        __agySyncItems[key] = syncSnapshot[key];
      }}
    }});
    __agyStorageReady = true;
    __agyLsRestore();
    __agyStorageMigrateLocal();
    var waiters = __agyStorageWaiters;
    __agyStorageWaiters = [];
    waiters.forEach(function (resolve) {{
      resolve(__agyStorageClone(__agyStorageItems));
    }});
    devlog("nativeStorage", "snapshot host siap: " +
      Object.keys(__agyStorageItems).length + " item profil " + __agyProfileSlug +
      ", storage sinkron " + Object.keys(__agySyncItems).length + " kunci" +
      ", kunci: " + Object.keys(__agyStorageItems).slice(0, 20).join(", "));
  }}
  window.__agySetStorage = __agyStorageSetSnapshot;
  if (__agyRuntime.storage || __agyRuntime.syncStorage) {{
    __agyStorageSetSnapshot(__agyRuntime.storage, __agyRuntime.syncStorage);
  }} else if (!__agyRuntime.storagePending) {{
    // Halaman splash/pemilih (tanpa core): tidak ada snapshot menyusul.
    __agyStorageReady = true;
  }}
  // Bila storagePending, host menyuntik snapshot via evaluate_script
  // sesudah navigasi; getItems menunggu (maks 5 detik) supaya UI
  // tidak membaca storage kosong lalu mengulang onboarding.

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
    // Storage sinkron persisten di host per profil (v0.3.0, sama
    // seperti nativeStorage; dulu localStorage origin-bound).
    // TIDAK berbagi storage dengan Antigravity resmi (Electron).
    storage: Object.freeze({{
      getItem: function (key) {{
        return Object.prototype.hasOwnProperty.call(__agySyncItems, key)
          ? __agySyncItems[key] : null;
      }},
      setItem: function (key, value) {{
        __agySyncItems[key] = String(value);
        var changes = {{}}; changes[key] = String(value);
        __agyStorageSend("sync", changes);
      }},
      removeItem: function (key) {{
        delete __agySyncItems[key];
        var changes = {{}}; changes[key] = null;
        __agyStorageSend("sync", changes);
      }}
    }})
  }});

  // ---- Titlebar terpadu (v0.2.6) ----
  // Jendela frameless: menu bar UI core jadi baris teratas, tombol
  // minimize/maximize/close overlay di kanan atas sebaris menu.
  // Drag hanya dari area KOSONG baris atas (target tanpa teks
  // langsung dan bukan elemen interaktif), jadi klik menu UI tidak
  // pernah ketelan drag. Resize dari tepi 6px via ipc host.
  var __agyIntegratedTitlebar = {integrated};
  var __agyMaximized = false;
  var __agyMaximizedCallbacks = [];
  var __agyMaxBtn = null;
  function __agyMaxIcon() {{
    return __agyMaximized
      ? '<svg width="10" height="10" viewBox="0 0 10 10"><path d="M2.5 0.5h7v7M0.5 2.5h7v7h-7z" fill="none" stroke="currentColor"/></svg>'
      : '<svg width="10" height="10" viewBox="0 0 10 10"><rect x="0.5" y="0.5" width="9" height="9" fill="none" stroke="currentColor"/></svg>';
  }}
  window.__agySetMaximized = function (value) {{
    __agyMaximized = !!value;
    if (__agyMaxBtn) {{
      __agyMaxBtn.innerHTML = __agyMaxIcon();
      __agyMaxBtn.title = __agyMaximized ? "Pulihkan" : "Maksimalkan";
    }}
    __agyMaximizedCallbacks.slice().forEach(function (cb) {{
      try {{ cb(__agyMaximized); }} catch (e) {{ /* abaikan */ }}
    }});
  }};
  function __agyTitlebarInstall() {{
    if (!__agyIntegratedTitlebar || !document.body ||
        document.getElementById("agyhost-titlebar")) {{ return; }}
    var bar = document.createElement("div");
    bar.id = "agyhost-titlebar";
    bar.style.cssText = "position:fixed;top:0;right:0;z-index:2147483646;" +
      "display:flex;pointer-events:none;font-family:'Segoe UI',sans-serif";
    function makeBtn(id, title, svg, action, danger) {{
      var btn = document.createElement("button");
      btn.id = id;
      btn.title = title;
      btn.innerHTML = svg;
      btn.style.cssText = "width:46px;height:32px;border:0;background:transparent;" +
        "color:#e8eaed;cursor:pointer;pointer-events:auto;display:flex;" +
        "align-items:center;justify-content:center;padding:0";
      btn.addEventListener("mouseenter", function () {{
        btn.style.background = danger ? "#e81123" : "rgba(255,255,255,.14)";
        if (danger) {{ btn.style.color = "#fff"; }}
      }});
      btn.addEventListener("mouseleave", function () {{
        btn.style.background = "transparent"; btn.style.color = "#e8eaed";
      }});
      btn.addEventListener("click", function () {{ ipc("window:" + action); }});
      btn.addEventListener("mousedown", function (event) {{ event.stopPropagation(); }});
      bar.appendChild(btn);
      return btn;
    }}
    makeBtn("agyhost-win-min", "Minimalkan",
      '<svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5h10" stroke="currentColor"/></svg>',
      "minimize", false);
    __agyMaxBtn = makeBtn("agyhost-win-max",
      __agyMaximized ? "Pulihkan" : "Maksimalkan", __agyMaxIcon(),
      "toggleMaximize", false);
    makeBtn("agyhost-win-close", "Tutup",
      '<svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor"/></svg>',
      "close", true);
    document.body.appendChild(bar);
  }}
  function __agyResizeDir(event) {{
    if (__agyMaximized) {{ return null; }}
    var edge = 6;
    var w = window.innerWidth, h = window.innerHeight;
    var left = event.clientX <= edge, right = event.clientX >= w - edge;
    var top = event.clientY <= edge, bottom = event.clientY >= h - edge;
    if (top && left) {{ return "northwest"; }}
    if (top && right) {{ return "northeast"; }}
    if (bottom && left) {{ return "southwest"; }}
    if (bottom && right) {{ return "southeast"; }}
    if (left) {{ return "west"; }}
    if (right) {{ return "east"; }}
    if (top) {{ return "north"; }}
    if (bottom) {{ return "south"; }}
    return null;
  }}
  function __agyIsDragArea(event) {{
    var target = event.target;
    // Elemen interaktif/overlay tidak pernah jadi area drag, supaya
    // klik Masuk/tambah akun/devlog/banner tidak ketelan drag.
    if (target && target.closest && target.closest(
        "button,a,input,select,textarea,label,[role='button']," +
        "[role='menuitem'],[contenteditable='true'],[onclick]," +
        ".profile,#agyhost-titlebar,#agyhost-devlog-btn," +
        "#agyhost-devlog-panel,#agy-update-banner," +
        "#agyhost-conflict-warning")) {{ return false; }}
    if (!__agyIsCoreOrigin) {{
      // Halaman inline host (splash/pemilih akun/error): seluruh
      // area kosong bisa buat drag jendela (bug LOQ: jendela tidak
      // bisa dipindah dari account manager), kecuali tombol
      // overlay kanan atas.
      if (event.clientY <= 36 &&
          event.clientX >= window.innerWidth - 140) {{ return false; }}
      return true;
    }}
    // UI core: baris atas 36px, di luar tombol overlay kanan.
    if (event.clientY > 36 || event.clientX >= window.innerWidth - 140) {{
      return false;
    }}
    if (!target || target === document.body) {{ return true; }}
    // Elemen menu punya teks langsung; area kosong menu bar tidak.
    for (var i = 0; i < target.childNodes.length; i++) {{
      var node = target.childNodes[i];
      if (node.nodeType === 3 && node.textContent.trim()) {{ return false; }}
    }}
    if (target.tagName === "svg" || target.tagName === "path" ||
        target.tagName === "IMG") {{ return false; }}
    return true;
  }}
  if (__agyIntegratedTitlebar) {{
    if (document.readyState === "loading") {{
      document.addEventListener("DOMContentLoaded", __agyTitlebarInstall);
    }} else {{ __agyTitlebarInstall(); }}
    document.addEventListener("mousedown", function (event) {{
      if (event.button !== 0) {{ return; }}
      __agyTitlebarInstall();
      var dir = __agyResizeDir(event);
      if (dir) {{
        event.preventDefault();
        ipc("window:resize:" + dir);
        return;
      }}
      if (__agyIsDragArea(event)) {{
        event.preventDefault();
        ipc("window:drag");
      }}
    }}, true);
    document.addEventListener("dblclick", function (event) {{
      if (__agyIsDragArea(event)) {{
        event.preventDefault();
        ipc("window:toggleMaximize");
      }}
    }}, true);
    document.addEventListener("mousemove", function (event) {{
      if (event.buttons) {{ return; }}
      var dir = __agyResizeDir(event);
      var cursor = "";
      if (dir === "north" || dir === "south") {{ cursor = "ns-resize"; }}
      else if (dir === "east" || dir === "west") {{ cursor = "ew-resize"; }}
      else if (dir === "northwest" || dir === "southeast") {{ cursor = "nwse-resize"; }}
      else if (dir === "northeast" || dir === "southwest") {{ cursor = "nesw-resize"; }}
      document.documentElement.style.cursor = cursor;
    }}, true);
  }}

  // ---- Bridge bentuk resmi preload Electron (REA Antigravity 2.40) ----
  // Bukti devtools LOQ v0.2.3: UI crash karena bridge shim lama salah
  // bentuk ("this.bridge.getItems is not a function",
  // "a.onStateChanged is not a function") padahal auth/network sehat.
  // Di bawah ini bentuknya persis preload resmi; yang belum bisa
  // diimplementasikan host Rust resolve nilai aman + log devlog,
  // tidak pernah throw "is not a function".
  function __agyStub(name, value) {{
    return function () {{
      devlog("bridge-stub", name + " dipanggil; host Rust belum mendukung, resolve nilai aman");
      return Promise.resolve(value);
    }};
  }}
  function __agySubscribe(name) {{
    return function (callback) {{
      devlog("bridge", name + " didaftarkan");
      return function () {{}};
    }};
  }}
  // Untuk bridge yang UI-nya menunggu hasil (browser internal,
  // computer preview): resolve nilai kosong membuat pane hitam
  // hang tanpa keterangan. Preload resmi me-reject dengan kode
  // stabil ("SIDECAR_MISSING: ...") yang bisa ditampilkan pane;
  // tiru itu supaya UI menampilkan error, bukan hitam selamanya.
  function __agyRejectStub(name) {{
    return function () {{
      var message = "SIDECAR_MISSING: " + name +
        " belum didukung AgyHost (host Rust tanpa actuator Electron). " +
        "Buka URL-nya di browser default saja.";
      devlog("bridge-stub", message);
      return Promise.reject(new Error(message));
    }};
  }}

  // nativeStorage resmi: getItems() -> Promise<object semua item>,
  // updateItems(changes) merge (null = hapus), onChanged(cb) ->
  // unsubscribe, cb menerima changes. Items persisten di host per
  // profil (lihat Storage persisten host di atas), bukan localStorage.
  window.nativeStorage = Object.freeze({{
    getItems: function () {{
      devlog("nativeStorage", "getItems: " +
        Object.keys(__agyStorageItems).length + " item, kunci: " +
        Object.keys(__agyStorageItems).slice(0, 20).join(", ") +
        (Object.keys(__agyStorageItems).length === 0
          ? " (KOSONG — onboarding akan muncul)" : ""));
      if (__agyStorageReady) {{
        return Promise.resolve(__agyStorageClone(__agyStorageItems));
      }}
      return new Promise(function (resolve) {{
        __agyStorageWaiters.push(resolve);
        setTimeout(function () {{
          if (!__agyStorageReady) {{
            __agyStorageReady = true;
            devlog("nativeStorage",
              "snapshot host tidak tiba dalam 5 detik; pakai item lokal");
            var waiters = __agyStorageWaiters;
            __agyStorageWaiters = [];
            waiters.forEach(function (r) {{
              r(__agyStorageClone(__agyStorageItems));
            }});
          }}
        }}, 5000);
      }});
    }},
    updateItems: function (changes) {{
      devlog("nativeStorage", "updateItems kunci: " +
        Object.keys(changes || {{}}).join(", "));
      try {{
        __agyStorageApplyLocal(changes || {{}});
        __agyStorageSend("update", changes || {{}});
        __agyStorageCallbacks.slice().forEach(function (cb) {{
          try {{ cb(changes); }} catch (e) {{ devlog("nativeStorage", "onChanged callback error: " + e); }}
        }});
      }} catch (e) {{ devlog("nativeStorage", "updateItems gagal: " + e); }}
      return Promise.resolve();
    }},
    onChanged: function (callback) {{
      __agyStorageCallbacks.push(callback);
      return function () {{
        var i = __agyStorageCallbacks.indexOf(callback);
        if (i >= 0) {{ __agyStorageCallbacks.splice(i, 1); }}
      }};
    }}
  }});

  // electronUpdater resmi: onStateChanged(cb) -> unsubscribe,
  // applyUpdate/quitAndInstall/checkForUpdates/getState semua Promise,
  // state berbentuk {{type:"idle"}}. Update AgyHost sendiri diurus
  // banner GitHub Releases host, bukan bridge ini; jawab jujur idle.
  var __agyUpdaterState = {{ type: "idle" }};
  var __agyUpdaterCallbacks = [];
  function __agyUpdaterNoop(name) {{
    return function () {{
      devlog("electronUpdater", name + " dipanggil; update host lewat banner Releases, state tetap idle");
      return Promise.resolve(__agyUpdaterState);
    }};
  }}
  window.electronUpdater = Object.freeze({{
    onStateChanged: function (callback) {{
      __agyUpdaterCallbacks.push(callback);
      return function () {{
        var i = __agyUpdaterCallbacks.indexOf(callback);
        if (i >= 0) {{ __agyUpdaterCallbacks.splice(i, 1); }}
      }};
    }},
    applyUpdate: __agyUpdaterNoop("applyUpdate"),
    quitAndInstall: __agyUpdaterNoop("quitAndInstall"),
    checkForUpdates: __agyUpdaterNoop("checkForUpdates"),
    getState: function () {{ return Promise.resolve(__agyUpdaterState); }}
  }});

  window.nativeNotifications = Object.freeze({{
    send: __agyStub("nativeNotifications.send", undefined),
    openSystemPreferences: function () {{
      ipc("openSettings:notifications");
      return Promise.resolve();
    }},
    onClicked: __agySubscribe("nativeNotifications.onClicked")
  }});
  // Dialog folder resmi preload: showOpenDialog -> Promise<string|undefined>,
  // showOpenMultipleFolderDialog -> Promise<string[]>. Bukan objek
  // Electron {{canceled,filePaths}}; bentuk lama membuat Add Folder
  // Create Project jatuh ke attach-media dan folder kosong ditolak.
  var __agyDialogSeq = 0;
  var __agyDialogWaiters = {{}};
  window.__agyDialogResult = function (id, paths) {{
    var waiter = __agyDialogWaiters[id];
    if (!waiter) {{ return; }}
    delete __agyDialogWaiters[id];
    var list = Array.isArray(paths) ? paths.filter(function (p) {{
      return typeof p === "string" && p.length > 0;
    }}) : [];
    devlog("dialog", waiter.method + " hasil=" +
      (list.length ? list.length + " folder" : "batal/kosong"));
    waiter.resolve(waiter.multiple ? list : list[0]);
  }};
  function __agyOpenFolderDialog(method, multiple) {{
    return new Promise(function (resolve) {{
      var id = ++__agyDialogSeq;
      __agyDialogWaiters[id] = {{ resolve: resolve, multiple: multiple, method: method }};
      devlog("dialog", method + " dibuka (picker folder Windows host)");
      ipc("dialog:open:" + id + ":" + (multiple ? "1" : "0"));
      setTimeout(function () {{
        if (__agyDialogWaiters[id]) {{
          delete __agyDialogWaiters[id];
          devlog("dialog", method + " timeout host; hasil batal");
          resolve(multiple ? [] : undefined);
        }}
      }}, 10 * 60 * 1000);
    }});
  }}
  window.dialog = Object.freeze({{
    showOpenDialog: function () {{
      return __agyOpenFolderDialog("dialog.showOpenDialog", false);
    }},
    showOpenMultipleFolderDialog: function () {{
      return __agyOpenFolderDialog("dialog.showOpenMultipleFolderDialog", true);
    }}
  }});
  window.logs = Object.freeze({{
    getElectronLogs: function () {{
      devlog("logs", "getElectronLogs dipanggil; log host ada di tray Buka log host");
      return Promise.resolve(__agyDevlogLines.slice());
    }}
  }});
  window.deepLink = Object.freeze({{
    onDeepLink: __agySubscribe("deepLink.onDeepLink"),
    getStoredDeepLink: __agyStub("deepLink.getStoredDeepLink", null)
  }});
  window.agent = Object.freeze({{
    updateActiveAgentCount: function (count) {{
      devlog("agent", "updateActiveAgentCount=" + count);
      return Promise.resolve();
    }}
  }});
  window.extensions = Object.freeze({{
    sendAuthorities: __agyStub("extensions.sendAuthorities", undefined)
  }});
  window.ide = Object.freeze({{
    isInstalled: __agyStub("ide.isInstalled", false)
  }});
  window.wsl = Object.freeze({{
    getState: __agyStub("wsl.getState", {{ available: false, distros: [] }}),
    connect: __agyStub("wsl.connect", {{ ok: false, message: "WSL belum didukung AgyHost" }})
  }});
  window.sshRemote = Object.freeze({{
    kind: "local",
    getState: __agyStub("sshRemote.getState", {{ available: false }}),
    listHosts: __agyStub("sshRemote.listHosts", []),
    chooseConfigFile: __agyStub("sshRemote.chooseConfigFile", null),
    forgetRecentHost: __agyStub("sshRemote.forgetRecentHost", undefined),
    connect: __agyStub("sshRemote.connect", {{ ok: false, code: "UNSUPPORTED", message: "SSH remote belum didukung AgyHost" }})
  }});
  // Computer preview resmi: open() me-reject "SIDECAR_MISSING: ..."
  // bila sidecar tidak ada, pane menampilkan error itu. Stub lama
  // resolve null membuat pane menunggu hitam; sekarang reject jujur.
  window.agyComputerPreview = Object.freeze({{
    open: __agyRejectStub("agyComputerPreview.open"),
    answer: __agyStub("agyComputerPreview.answer", undefined),
    renew: __agyStub("agyComputerPreview.renew", undefined),
    close: __agyStub("agyComputerPreview.close", undefined),
    getActive: __agyStub("agyComputerPreview.getActive", false),
    onActive: __agySubscribe("agyComputerPreview.onActive"),
    getActiveAgents: __agyStub("agyComputerPreview.getActiveAgents", []),
    onActiveAgents: __agySubscribe("agyComputerPreview.onActiveAgents")
  }});

  // ---- Zoom (v0.3.1): Ctrl+ / Ctrl- / Ctrl+0 ----
  // Zoom sungguhan diterapkan host ke WebView2 native (wry zoom),
  // langkah 10% rentang 50%–200%, tersimpan di settings host.
  // Shim menangkap shortcut (capture, hanya kombinasi ini supaya
  // tidak bentrok shortcut UI core), meneruskannya via ipc, dan
  // menampilkan indikator persen sebentar.
  var __agyZoomPercent = {zoom_percent};
  var __agyZoomIndicator = null;
  var __agyZoomTimer = null;
  window.__agySetZoom = function (percent, show) {{
    __agyZoomPercent = percent;
    if (!show || !document.body) {{ return; }}
    if (!__agyZoomIndicator) {{
      __agyZoomIndicator = document.createElement("div");
      __agyZoomIndicator.id = "agyhost-zoom-indicator";
      __agyZoomIndicator.style.cssText = "position:fixed;top:44px;left:50%;" +
        "transform:translateX(-50%);z-index:2147483647;pointer-events:none;" +
        "background:rgba(20,20,20,.88);color:#fff;border:1px solid #555;" +
        "border-radius:999px;padding:4px 14px;font:13px 'Segoe UI',sans-serif;" +
        "opacity:0;transition:opacity .18s";
      document.body.appendChild(__agyZoomIndicator);
    }}
    __agyZoomIndicator.textContent = percent + "%";
    __agyZoomIndicator.style.opacity = "1";
    if (__agyZoomTimer) {{ clearTimeout(__agyZoomTimer); }}
    __agyZoomTimer = setTimeout(function () {{
      if (__agyZoomIndicator) {{ __agyZoomIndicator.style.opacity = "0"; }}
    }}, 900);
  }};
  function __agyZoom(action) {{ ipc("window:" + action); }}
  window.addEventListener("keydown", function (event) {{
    if (!event.ctrlKey || event.altKey || event.metaKey) {{ return; }}
    var key = event.key;
    if (key === "=" || key === "+" || key === "Add") {{
      event.preventDefault(); event.stopPropagation();
      __agyZoom("zoomIn");
    }} else if (key === "-" || key === "_" || key === "Subtract") {{
      event.preventDefault(); event.stopPropagation();
      __agyZoom("zoomOut");
    }} else if (key === "0") {{
      event.preventDefault(); event.stopPropagation();
      __agyZoom("zoomReset");
    }}
  }}, true);

  // ---- Peringatan konflik conversation (v0.3.1) ----
  // Host mendeteksi Antigravity resmi/core lain yang jalan dengan
  // data sama (penyebab banner "This conversation is also open in
  // another app") lalu memanggil ini. Banner bisa ditutup; pesan
  // sama tidak ditampilkan lagi di halaman ini sesudah ditutup.
  var __agyWarnDismissed = "";
  var __agyWarnPending = "";
  function __agyWarnInstall() {{
    if (!__agyWarnPending || !document.body) {{ return; }}
    if (__agyWarnPending === __agyWarnDismissed) {{ return; }}
    var old = document.getElementById("agyhost-conflict-warning");
    if (old) {{ old.remove(); }}
    var bar = document.createElement("div");
    bar.id = "agyhost-conflict-warning";
    bar.style.cssText = "position:fixed;top:40px;left:50%;" +
      "transform:translateX(-50%);z-index:2147483646;max-width:min(720px,92vw);" +
      "background:rgba(69,39,4,.96);color:#fde68a;border:1px solid #b45309;" +
      "border-radius:8px;padding:8px 12px;font:13px/1.45 'Segoe UI',sans-serif;" +
      "display:flex;gap:10px;align-items:flex-start;pointer-events:auto;" +
      "box-shadow:0 8px 32px rgba(0,0,0,.55)";
    var text = document.createElement("span");
    text.textContent = __agyWarnPending;
    text.style.flex = "1";
    var close = document.createElement("button");
    close.textContent = "Tutup";
    close.style.cssText = "background:transparent;color:#fde68a;" +
      "border:1px solid #b45309;border-radius:5px;padding:2px 10px;" +
      "font:12px 'Segoe UI',sans-serif;cursor:pointer";
    close.addEventListener("click", function () {{
      __agyWarnDismissed = __agyWarnPending;
      bar.remove();
    }});
    bar.appendChild(text); bar.appendChild(close);
    document.body.appendChild(bar);
  }}
  window.__agyHostWarn = function (message) {{
    __agyWarnPending = String(message || "");
    devlog("peringatan", __agyWarnPending);
    __agyWarnInstall();
  }};
  if (document.readyState === "loading") {{
    document.addEventListener("DOMContentLoaded", __agyWarnInstall);
  }}

  // electronNative resmi: window controls diteruskan ke host via ipc,
  // sisanya stub jujur resolve nilai aman.
  function __agyWindowControl(action) {{
    return function () {{
      ipc("window:" + action);
      return Promise.resolve();
    }};
  }}
  window.electronNative = Object.freeze({{
    getZoomLevel: function () {{ return __agyZoomPercent / 100; }},
    getPathForFile: function (file) {{ return (file && file.path) || ""; }},
    setTitleBarOverlay: __agyStub("electronNative.setTitleBarOverlay", undefined),
    minimize: __agyWindowControl("minimize"),
    maximize: __agyWindowControl("maximize"),
    unmaximize: __agyWindowControl("unmaximize"),
    isMaximized: function () {{ return Promise.resolve(__agyMaximized); }},
    onMaximizedChange: function (callback) {{
      __agyMaximizedCallbacks.push(callback);
      return function () {{
        var i = __agyMaximizedCallbacks.indexOf(callback);
        if (i >= 0) {{ __agyMaximizedCallbacks.splice(i, 1); }}
      }};
    }},
    close: __agyWindowControl("close"),
    toggleDevTools: __agyWindowControl("toggleDevTools"),
    zoomIn: function () {{ __agyZoom("zoomIn"); }},
    zoomOut: function () {{ __agyZoom("zoomOut"); }},
    resetZoom: function () {{ __agyZoom("zoomReset"); }},
    openExternal: function (url) {{
      ipc("openUrl:" + String(url || ""));
      return Promise.resolve();
    }},
    relaunchApp: __agyWindowControl("relaunch"),
    revealInFilePicker: function (path) {{
      devlog("bridge-stub", "electronNative.revealInFilePicker belum didukung: " + path);
      return Promise.resolve();
    }},
    getDefaultDownloadDirectory: __agyStub("electronNative.getDefaultDownloadDirectory", __agyHome),
    showContextMenu: __agyStub("electronNative.showContextMenu", null),
    closeContextMenu: __agyStub("electronNative.closeContextMenu", undefined),
    listChromeProfiles: __agyStub("electronNative.listChromeProfiles", []),
    scriptJailProtocol: 0,
    // Browser internal resmi = WebContentsView guest Electron
    // (electronNative.wcvBrowser) + actuatorProxy ke sidecar.
    // Host Rust/WebView2 tidak punya guest itu; tanpa bridge ini
    // tab browser UI menunggu hitam (kasus google.com hitam).
    // Jawab jujur: acquire/show/navigate reject SIDECAR_MISSING
    // supaya pane menampilkan error, dan navigate membuka URL di
    // browser default sekali per URL sebagai jalur yang benar.
    wcvBrowser: Object.freeze({{
      isThreeLayerStack: false,
      acquire: __agyRejectStub("electronNative.wcvBrowser.acquire"),
      show: __agyRejectStub("electronNative.wcvBrowser.show"),
      hide: __agyStub("electronNative.wcvBrowser.hide", undefined),
      setBounds: __agyStub("electronNative.wcvBrowser.setBounds", undefined),
      setThemeColor: __agyStub("electronNative.wcvBrowser.setThemeColor", undefined),
      setPinned: __agyStub("electronNative.wcvBrowser.setPinned", undefined),
      setAgentControlling: __agyStub("electronNative.wcvBrowser.setAgentControlling", undefined),
      setOverlayActive: __agyStub("electronNative.wcvBrowser.setOverlayActive", undefined),
      setPortalOverlayOpen: __agyStub("electronNative.wcvBrowser.setPortalOverlayOpen", undefined),
      elevate: __agyRejectStub("electronNative.wcvBrowser.elevate"),
      setDragOver: __agyStub("electronNative.wcvBrowser.setDragOver", undefined),
      demote: __agyStub("electronNative.wcvBrowser.demote", undefined),
      find: __agyRejectStub("electronNative.wcvBrowser.find"),
      stopFind: __agyStub("electronNative.wcvBrowser.stopFind", undefined),
      focusHub: __agyStub("electronNative.wcvBrowser.focusHub", undefined),
      navigate: function (tabKey, url) {{
        var target = String(url || "");
        devlog("bridge-stub", "browser internal belum didukung AgyHost; " +
          "buka di browser default: " + __agyPathOnly(target));
        if (/^https?:\/\//.test(target) &&
            window.__agyWcvOpened !== target) {{
          window.__agyWcvOpened = target;
          ipc("openUrl:" + target);
        }}
        return Promise.reject(new Error(
          "SIDECAR_MISSING: browser internal belum didukung AgyHost; " +
          "URL dibuka di browser default."));
      }},
      control: __agyRejectStub("electronNative.wcvBrowser.control"),
      sendMouse: __agyRejectStub("electronNative.wcvBrowser.sendMouse"),
      sendKey: __agyRejectStub("electronNative.wcvBrowser.sendKey"),
      insertText: __agyRejectStub("electronNative.wcvBrowser.insertText"),
      setViewportSize: __agyStub("electronNative.wcvBrowser.setViewportSize", undefined),
      capturePage: __agyRejectStub("electronNative.wcvBrowser.capturePage"),
      dispose: __agyStub("electronNative.wcvBrowser.dispose", undefined),
      onGuestEvent: __agySubscribe("electronNative.wcvBrowser.onGuestEvent"),
      onZOrderChanged: __agySubscribe("electronNative.wcvBrowser.onZOrderChanged"),
      onShortcutForwarded: __agySubscribe("electronNative.wcvBrowser.onShortcutForwarded"),
      onCursorChanged: __agySubscribe("electronNative.wcvBrowser.onCursorChanged"),
      pushCursorState: __agyStub("electronNative.wcvBrowser.pushCursorState", undefined),
      onRemoteControlCommand: __agySubscribe("electronNative.wcvBrowser.onRemoteControlCommand"),
      ackRemoteControlCommand: __agyStub("electronNative.wcvBrowser.ackRemoteControlCommand", undefined),
      reclaimRemoteControl: __agyRejectStub("electronNative.wcvBrowser.reclaimRemoteControl")
    }}),
    actuatorProxy: Object.freeze({{
      unary: __agyRejectStub("electronNative.actuatorProxy.unary"),
      startStream: function () {{
        devlog("bridge-stub", "electronNative.actuatorProxy.startStream belum didukung AgyHost");
      }},
      cancelStream: function () {{}},
      onStreamEvent: __agySubscribe("electronNative.actuatorProxy.onStreamEvent")
    }})
  }});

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

  // ---- Branding Rustivity (v0.3.4) ----
  // Menu bar UI core adalah DOM core, jadi branding dilakukan
  // patch DOM hati-hati dari shim: HANYA label menu bar persis
  // "Antigravity" di baris atas dan dropdown-nya (item Version /
  // Check for Updates) yang diubah. Kata Antigravity di
  // conversation/settings/terms tidak disentuh. MutationObserver
  // memasang ulang patch bila React me-render ulang menu.
  // "Rustivity" = nama tampilan AgyHost, bukan produk resmi Google;
  // core/model/kuota tetap Antigravity resmi.
  var __agyHostVersion = "{host_version}";
  var __agyCoreVersion =
    (window.__APP_CONFIG__ && window.__APP_CONFIG__.appVersion) || "";
  function __agyElText(el) {{
    return el && el.textContent ? String(el.textContent).trim() : "";
  }}
  // Discord RPC (v0.3.9): details HANYA nama project, state
  // model aktif. UI core bisa hidup di iframe same-origin, jadi
  // scan dokumen utama + semua iframe yang bisa diakses.
  var __agyRpcProject = "";
  var __agyRpcModel = "";
  var __agyRpcProjLog = "";
  var __agyRpcModelLog = "";
  function __agyRpcDocs() {{
    var docs = [document];
    try {{
      var frames = document.querySelectorAll("iframe");
      for (var i = 0; i < frames.length; i++) {{
        try {{
          var d = frames[i].contentDocument;
          if (d && docs.indexOf(d) < 0) {{ docs.push(d); }}
        }} catch (e) {{}}
      }}
    }} catch (e) {{}}
    return docs;
  }}
  function __agyRpcValidName(name) {{
    if (!name || name.length > 60 || name.indexOf("@") >= 0) {{
      return false;
    }}
    return !/^(Antigravity|Rustivity|Workspace|Projects|Conversations|New Conversation|Automations|Plugins|Settings|Idle)$/i
      .test(name);
  }}
  function __agyRpcClean(t) {{
    return String(t || "").replace(/\s+/g, " ").trim();
  }}
  function __agyDetectProject() {{
    try {{
      var cands = [];
      var docs = __agyRpcDocs();
      for (var di = 0; di < docs.length; di++) {{
        var doc = docs[di];
        var nodes = doc.querySelectorAll("span,div,a,button,li,h1,h2");
        for (var i = 0; i < nodes.length; i++) {{
          var el = nodes[i];
          var text = __agyRpcClean(__agyElText(el));
          if (!text || text.length > 140) {{ continue; }}
          var rect = null;
          try {{ rect = el.getBoundingClientRect(); }} catch (e) {{}}
          // Breadcrumb "Project / Judul chat" di area atas.
          if (text.indexOf(" / ") >= 0 && rect && rect.width > 0 &&
              rect.width < 900 && rect.top >= 0 && rect.top < 220) {{
            var first = text.split(" / ")[0].trim();
            if (__agyRpcValidName(first)) {{
              cands.push({{ name: first, score: 100 - Math.min(rect.width, 900) / 20,
                source: "breadcrumb" }});
            }}
          }}
        }}
        // Folder project sidebar: elemen folder yang diikuti
        // conversation aktif bertanda "now"/aria-current.
        var all = doc.querySelectorAll("div,span,li,button,a");
        var lastFolder = "";
        for (var j = 0; j < all.length; j++) {{
          var t2 = __agyRpcClean(__agyElText(all[j]));
          if (!t2 || t2.length > 60) {{ continue; }}
          var r2 = null;
          try {{ r2 = all[j].getBoundingClientRect(); }} catch (e) {{}}
          if (!r2 || r2.width <= 0 || r2.left > 420) {{ continue; }}
          if (/\bnow$/i.test(t2) && lastFolder) {{
            cands.push({{ name: lastFolder, score: 80, source: "sidebar" }});
          }}
          if (__agyRpcValidName(t2) &&
              !/\b(now|\d+[hdmw]|just now)$/i.test(t2) &&
              all[j].children.length <= 2) {{
            lastFolder = t2;
          }}
        }}
        var title = __agyRpcClean(doc.title);
        if (title.indexOf(" / ") >= 0) {{
          var seg = title.split(" / ")[0].trim();
          if (__agyRpcValidName(seg)) {{
            cands.push({{ name: seg, score: 60, source: "title-breadcrumb" }});
          }}
        }} else if (title) {{
          var parts = title.split(/\s+[-—|]\s+/);
          while (parts.length &&
              /^(Antigravity|Rustivity)$/i.test(parts[parts.length - 1].trim())) {{
            parts.pop();
          }}
          if (parts.length >= 2) {{
            var proj = parts[parts.length - 1].trim();
            if (__agyRpcValidName(proj)) {{
              cands.push({{ name: proj, score: 50, source: "title" }});
            }}
          }}
        }}
      }}
      cands.sort(function (a, b) {{ return b.score - a.score; }});
      var logKey = "p:" + cands.slice(0, 5).map(function (c) {{
        return c.name + "(" + c.source + ")";
      }}).join(",");
      if (logKey !== __agyRpcProjLog) {{
        __agyRpcProjLog = logKey;
        devlog("rpc", "kandidat project: " +
          (cands.length ? logKey.slice(2) : "(kosong)"));
      }}
      var name = cands.length ? cands[0].name : "";
      if (!name && !__agyRpcProject) {{ name = "Workspace"; }}
      if (name && name !== __agyRpcProject) {{
        __agyRpcProject = name;
        devlog("rpc", "project=" + name);
        ipc("rpc:project:" + encodeURIComponent(name));
      }}
    }} catch (e) {{
      devlog("rpc", "deteksi project gagal: " + e);
    }}
  }}
  var __agyModelRe =
    /\b(Gemini|Claude|GPT|ChatGPT|DeepSeek|Qwen|Llama|Mistral)\b[ A-Za-z0-9.\-]{{0,40}}?\b(Low|Medium|High|Pro|Flash|Ultra|Max|Turbo|Thinking)\b/;
  function __agyDetectModel() {{
    try {{
      var cands = [];
      var docs = __agyRpcDocs();
      for (var di = 0; di < docs.length; di++) {{
        var nodes = docs[di].querySelectorAll(
          "button,[role='button'],span,div,li,a");
        var vh = window.innerHeight || 0;
        for (var i = 0; i < nodes.length; i++) {{
          var el = nodes[i];
          if (el.children && el.children.length > 6) {{ continue; }}
          var raw = __agyRpcClean(__agyElText(el)) ||
            __agyRpcClean(el.getAttribute &&
              (el.getAttribute("aria-label") || el.getAttribute("title")));
          if (!raw || raw.length > 90) {{ continue; }}
          var m = raw.match(__agyModelRe);
          if (!m) {{ continue; }}
          var name = __agyRpcClean(m[0]);
          var rect = null;
          try {{ rect = el.getBoundingClientRect(); }} catch (e) {{}}
          var score = 0;
          if (rect && rect.width > 0) {{
            if (vh && rect.top > vh * 0.55) {{ score += 100; }}
            if (rect.height > 0 && rect.height < 60) {{ score += 20; }}
            score -= Math.min(rect.width, 900) / 30;
          }}
          if (el.tagName === "BUTTON" ||
              (el.getAttribute && el.getAttribute("role") === "button")) {{
            score += 15;
          }}
          if (raw.length === name.length) {{ score += 25; }}
          cands.push({{ name: name, score: score }});
        }}
      }}
      cands.sort(function (a, b) {{ return b.score - a.score; }});
      var seen = {{}};
      var uniq = [];
      for (var k = 0; k < cands.length; k++) {{
        if (!seen[cands[k].name]) {{
          seen[cands[k].name] = 1;
          uniq.push(cands[k].name);
        }}
      }}
      var logKey = "m:" + uniq.slice(0, 5).join(",");
      if (logKey !== __agyRpcModelLog) {{
        __agyRpcModelLog = logKey;
        devlog("rpc", "kandidat model: " +
          (uniq.length ? uniq.slice(0, 5).join(", ") : "(kosong)"));
      }}
      var best = cands.length ? cands[0].name : "";
      if (best && best !== __agyRpcModel) {{
        __agyRpcModel = best;
        devlog("rpc", "model=" + best);
        ipc("rpc:model:" + encodeURIComponent(best));
      }}
    }} catch (e) {{
      devlog("rpc", "deteksi model gagal: " + e);
    }}
  }}
  window.__agyDetectProject = __agyDetectProject;
  window.__agyDetectModel = __agyDetectModel;

  // Auth dari UI (v0.4.2): email+plan/Sign Out tampil = signed_in,
  // walau file token core tidak ketemu host. Email dikirim ke host
  // lokal buat kartu akun, TIDAK ditulis ke devlog/log.
  var __agyAuthState = "";
  // Overlay callback di layar login core (v0.4.5): sesudah logout/
  // login ulang user masuk halaman login core, account manager
  // tidak terjangkau, jadi kolom callback harus ada DI SINI.
  // Panel kecil pojok kiri bawah, tidak menutupi tombol login di
  // tengah. URL callback tidak disimpan/dilog; input dikosongkan
  // sesudah kirim, host memvalidasi + meredaksi query-nya.
  function __agyLoginCallbackOverlay(show) {{
    try {{
      var panel = document.getElementById("agyhost-login-callback");
      if (!show) {{
        if (panel) {{ panel.style.display = "none"; }}
        return;
      }}
      if (!document.body) {{ return; }}
      if (!panel) {{
        panel = document.createElement("div");
        panel.id = "agyhost-login-callback";
        panel.style.cssText = "position:fixed;left:10px;bottom:10px;" +
          "z-index:2147483646;width:min(430px,calc(100vw - 20px));" +
          "box-sizing:border-box;background:rgba(24,10,10,.94);" +
          "color:#ffe9d6;border:1px solid rgba(255,150,80,.45);" +
          "border-radius:10px;padding:10px 12px;pointer-events:auto;" +
          "box-shadow:0 8px 32px rgba(0,0,0,.55);" +
          "font:12px/1.45 system-ui,sans-serif";
        var title = document.createElement("div");
        title.textContent = "Rustivity — login macet di Chrome?";
        title.style.cssText = "font-weight:700;margin-bottom:4px";
        var hint = document.createElement("div");
        var enginePort = (window.__APP_CONFIG__ && window.__APP_CONFIG__.enginePort) || location.port || "?";
        hint.textContent = "Port UI core: " + enginePort + ". Salin URL http://localhost:<port>/auth/callback?..." +
          " dari address bar Chrome (varian /oauth/callback, /callback diterima), tempel di sini.";
        hint.style.cssText = "opacity:.85;margin-bottom:8px";
        var row = document.createElement("div");
        row.style.cssText = "display:flex;gap:6px;flex-wrap:wrap";
        var input = document.createElement("input");
        input.id = "agyhost-login-callback-url";
        input.type = "text";
        input.autocomplete = "off";
        input.spellcheck = false;
        input.placeholder = "Tempel URL callback localhost";
        input.style.cssText = "flex:1 1 190px;min-width:0;box-sizing:border-box;" +
          "background:#1c1c1e;color:#fff;border:1px solid #555;" +
          "border-radius:6px;padding:6px 8px;font:12px monospace";
        var send = document.createElement("button");
        send.textContent = "Kirim callback";
        send.style.cssText = "background:#e85d04;color:#fff;border:0;" +
          "border-radius:6px;padding:6px 10px;font:600 12px system-ui;" +
          "cursor:pointer";
        var accounts = document.createElement("button");
        accounts.textContent = "Account manager";
        accounts.style.cssText = "background:transparent;color:#ffb37a;" +
          "border:1px solid rgba(255,150,80,.55);border-radius:6px;" +
          "padding:6px 10px;font:600 12px system-ui;cursor:pointer";
        function submit() {{
          var url = String(input.value || "").trim();
          if (!url) {{ input.focus(); return; }}
          input.value = "";
          devlog("auth", "callback ditempel di overlay layar login; diteruskan ke host");
          ipc("auth:callback:" + encodeURIComponent(url));
        }}
        send.addEventListener("click", submit);
        input.addEventListener("keydown", function (event) {{
          event.stopPropagation();
          if (event.key === "Enter") {{
            event.preventDefault();
            submit();
          }}
        }});
        accounts.addEventListener("click", function () {{
          ipc("switchAccount:");
        }});
        row.appendChild(input);
        row.appendChild(send);
        row.appendChild(accounts);
        panel.appendChild(title);
        panel.appendChild(hint);
        panel.appendChild(row);
        document.body.appendChild(panel);
      }}
      panel.style.display = "block";
    }} catch (e) {{ devlog("auth", "overlay callback gagal: " + e); }}
  }}
  window.__agyLoginCallbackOverlay = __agyLoginCallbackOverlay;
  function __agyDetectAuth() {{
    try {{
      var signedIn = false, loginScreen = false, email = "";
      var docs = __agyRpcDocs();
      for (var di = 0; di < docs.length; di++) {{
        var text = docs[di].body ? String(docs[di].body.innerText || "") : "";
        var appShell =
          (/New Conversation/.test(text) && /Projects/.test(text)) ||
          /Ask anything/.test(text) ||
          (/This Computer/.test(text) && /Turbo|Claude|Gemini|GPT/.test(text));
        if (appShell) {{ signedIn = true; }}
        if (!appShell &&
            /Welcome to (Antigravity|Rustivity)/.test(text) &&
            /Continue with Google/.test(text)) {{
          loginScreen = true;
        }}
        if (/Sign Out|Your plan:/.test(text)) {{ signedIn = true; }}
        if (/No Model Selected/.test(text)) {{
          if (!window.__agyNoModelSent) {{
            window.__agyNoModelSent = 1;
            devlog("auth", "No Model Selected; akun belum siap");
            ipc("auth:no-model");
          }}
        }}
        var m = text.match(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{{2,}}/);
        if (m && /Sign Out|Your plan:|Settings/.test(text)) {{
          signedIn = true; email = m[0];
        }}
      }}
      var state = signedIn ? "signed-in" : (loginScreen ? "login-screen" : "clear");
      // Overlay callback mengikuti layar login tiap scan, bukan
      // hanya saat state berubah: React bisa membuang panelnya,
      // dan sesudah logout state bisa sudah login-screen.
      __agyLoginCallbackOverlay(state === "login-screen");
      var key = state + ":" + email;
      if (key !== __agyAuthState) {{
        __agyAuthState = key;
        if (state === "signed-in") {{
          devlog("auth", "UI signed_in (app shell/email tampil)");
          ipc("auth:signed-in:" + encodeURIComponent(email));
        }} else if (state === "login-screen") {{
          devlog("auth", "layar login tampil; fallback Copy sign-in link / Enter authorization code tersedia di layar");
          ipc("auth:login-screen");
        }} else {{
          ipc("auth:clear");
        }}
      }}
    }} catch (e) {{ devlog("auth", "deteksi gagal: " + e); }}
  }}
  window.__agyDetectAuth = __agyDetectAuth;
  setInterval(function () {{
    __agyDetectProject(); __agyDetectModel(); __agyDetectAuth();
  }}, 1000);
  setTimeout(function () {{
    __agyDetectProject(); __agyDetectModel(); __agyDetectAuth();
  }}, 800);
  function __agyElRect(el) {{
    try {{ return el.getBoundingClientRect(); }} catch (e) {{ return null; }}
  }}
  function __agyReplaceElText(el, text) {{
    var done = false;
    (function walk(node) {{
      for (var i = 0; i < node.childNodes.length; i++) {{
        var child = node.childNodes[i];
        if (child.nodeType === 3 && child.textContent.trim()) {{
          child.textContent = done ? "" : text;
          done = true;
        }} else if (child.nodeType === 1) {{ walk(child); }}
      }}
    }})(el);
    if (!done) {{ el.textContent = text; }}
  }}
  // Kandidat elemen menu: daun/nyaris daun saja (anak <= 4) supaya
  // textContent kontainer besar tidak ikut dihitung dan kata
  // Antigravity di isi conversation tidak pernah kena.
  function __agyMenuCandidates() {{
    var nodes = document.querySelectorAll(
      "button,[role='menuitem'],[role='button'],a,li,span,div");
    var out = [];
    for (var i = 0; i < nodes.length; i++) {{
      var el = nodes[i];
      if (el.children && el.children.length > 4) {{ continue; }}
      if (el.id && el.id.indexOf("agyhost-") === 0) {{ continue; }}
      if (el.closest && el.closest("#agyhost-rustivity-features")) {{
        continue;
      }}
      out.push(el);
    }}
    return out;
  }}
  function __agyFindMenuExact(text, maxTop, maxLeft) {{
    var best = null;
    var bestArea = Infinity;
    var nodes = __agyMenuCandidates();
    for (var i = 0; i < nodes.length; i++) {{
      var el = nodes[i];
      var raw = el.textContent || "";
      if (raw.length > 48 || raw.trim() !== text) {{ continue; }}
      var rect = __agyElRect(el);
      if (!rect || rect.width <= 0 || rect.top > maxTop ||
          rect.left > maxLeft) {{ continue; }}
      var area = rect.width * Math.max(rect.height, 1);
      if (area < bestArea) {{ best = el; bestArea = area; }}
    }}
    return best;
  }}
  // Item versi dropdown: "Version 2.42.0.0" sebelum patch, atau
  // "Rustivity v<host> · Core <core>" sesudah patch (supaya bagian
  // fitur bisa dipasang ulang bila React membuangnya).
  function __agyFindVersionItem() {{
    var best = null;
    var bestArea = Infinity;
    var nodes = __agyMenuCandidates();
    for (var i = 0; i < nodes.length; i++) {{
      var el = nodes[i];
      var text = __agyElText(el);
      var match = text.match(/^Version\s+([0-9][0-9A-Za-z.\-]*)$/) ||
        text.match(/^Rustivity v[0-9][0-9A-Za-z.\-]*(?:\s+·\s+Core\s+([0-9][0-9A-Za-z.\-]*))?$/);
      if (!match) {{ continue; }}
      var rect = __agyElRect(el);
      if (!rect || rect.width <= 0 || rect.top > 400 ||
          rect.left > 500) {{ continue; }}
      var area = rect.width * Math.max(rect.height, 1);
      if (area < bestArea) {{
        best = {{ el: el, core: match[1] || __agyCoreVersion }};
        bestArea = area;
      }}
    }}
    return best;
  }}
  function __agyCloseCoreMenu() {{
    try {{
      document.dispatchEvent(new KeyboardEvent("keydown",
        {{ key: "Escape", bubbles: true }}));
    }} catch (e) {{ /* abaikan */ }}
  }}
  function __agyFeatureItem(label, action) {{
    var item = document.createElement("div");
    item.setAttribute("role", "menuitem");
    item.textContent = label;
    // Semua item fitur wajib bisa diklik dan beraksi (v0.3.5);
    // item info non-klik tidak dimasukkan ke menu.
    item.style.cssText = "padding:5px 12px;font:inherit;color:inherit;" +
      "white-space:nowrap;cursor:pointer;";
    if (action) {{
      item.addEventListener("mouseenter", function () {{
        item.style.background = "rgba(255,255,255,.09)";
      }});
      item.addEventListener("mouseleave", function () {{
        item.style.background = "transparent";
      }});
      item.addEventListener("click", function (event) {{
        event.preventDefault();
        event.stopPropagation();
        __agyCloseCoreMenu();
        action();
      }});
    }}
    return item;
  }}
  function __agyRustivityFeatures() {{
    var section = document.createElement("div");
    section.id = "agyhost-rustivity-features";
    section.style.cssText = "border-top:1px solid rgba(255,255,255,.14);" +
      "margin-top:4px;padding:4px 0;max-height:46vh;overflow-y:auto";
    var header = document.createElement("div");
    header.textContent = "Fitur Rustivity (AgyHost v" +
      __agyHostVersion + ")";
    header.style.cssText = "padding:5px 12px;font:inherit;" +
      "opacity:.6;white-space:nowrap";
    section.appendChild(header);
    section.appendChild(__agyFeatureItem(
      "Account manager — Ctrl+Shift+A",
      function () {{ ipc("switchAccount:"); }}));
    section.appendChild(__agyFeatureItem(
      "Zoom in — Ctrl++", function () {{ __agyZoom("zoomIn"); }}));
    section.appendChild(__agyFeatureItem(
      "Zoom out — Ctrl+-", function () {{ __agyZoom("zoomOut"); }}));
    section.appendChild(__agyFeatureItem(
      "Zoom reset 100% — Ctrl+0",
      function () {{ __agyZoom("zoomReset"); }}));
    section.appendChild(__agyFeatureItem(
      "Devlog — Ctrl+Shift+L",
      function () {{ __agyDevlogInstall(); __agyDevlogToggle(); }}));
    section.appendChild(__agyFeatureItem(
      "Mode hemat RAM eksperimental (toggle, restart)",
      function () {{ ipc("settings:toggleLowRam"); }}));
    section.appendChild(__agyFeatureItem(
      "Discord Rich Presence (toggle)",
      function () {{ ipc("settings:toggleDiscordRpc"); }}));
    section.appendChild(__agyFeatureItem(
      "Cek update Rustivity",
      function () {{ ipc("update:check"); }}));
    return section;
  }}
  function __agyPatchRustivityMenu() {{
    // Hanya halaman UI core (origin loopback berport); splash/
    // pemilih akun host sudah berbranding Rustivity dari Rust.
    if (!__agyPort || !document.body) {{ return; }}
    if (document.title === "Antigravity") {{
      document.title = "Rustivity";
    }}
    var label = __agyFindMenuExact("Antigravity", 48, 320);
    if (label) {{ __agyReplaceElText(label, "Rustivity"); }}
    // Heading login saja (v0.4.2): "Welcome to Antigravity" ->
    // "Welcome to Rustivity". Terms/conversation tidak disentuh
    // karena hanya elemen heading persis teks itu.
    var docs = __agyRpcDocs();
    for (var di = 0; di < docs.length; di++) {{
      var heads = docs[di].querySelectorAll("h1,h2,h3,div,span,p");
      for (var hi = 0; hi < heads.length; hi++) {{
        var el = heads[hi];
        if (el.children && el.children.length > 2) {{ continue; }}
        if (__agyElText(el) === "Welcome to Antigravity") {{
          __agyReplaceElText(el, "Welcome to Rustivity");
        }}
      }}
    }}

    var version = __agyFindVersionItem();
    if (version) {{
      var wanted = "Rustivity v" + __agyHostVersion +
        (version.core ? " · Core " + version.core : "");
      if (__agyElText(version.el) !== wanted) {{
        __agyReplaceElText(version.el, wanted);
      }}
    }}
    var check = __agyFindMenuExact("Check for Updates", 400, 500);
    if (check && !check.__agyRustivityBound) {{
      check.__agyRustivityBound = true;
      // Capture + stopPropagation: handler core tidak ikut jalan,
      // klik ini mengecek update HOST (banner/dialog Releases).
      check.addEventListener("click", function (event) {{
        event.preventDefault();
        event.stopPropagation();
        __agyCloseCoreMenu();
        devlog("rustivity",
          "Check for Updates -> cek update host v" + __agyHostVersion);
        ipc("update:check");
      }}, true);
    }}
    if (version && check &&
        !document.getElementById("agyhost-rustivity-features")) {{
      // Kontainer dropdown = leluhur terkecil item Version yang
      // juga memuat Check for Updates.
      var container = version.el;
      for (var depth = 0; depth < 7 && container; depth++) {{
        container = container.parentElement;
        if (container && container.contains &&
            container.contains(check)) {{
          var rect = __agyElRect(container);
          if (!rect || rect.width <= 560) {{
            container.appendChild(__agyRustivityFeatures());
          }}
          break;
        }}
      }}
    }}
  }}
  window.__agyPatchRustivityMenu = __agyPatchRustivityMenu;
  if (__agyPort && window.MutationObserver) {{
    var __agyRustivityTimer = null;
    var __agyRustivityObserver = new MutationObserver(function () {{
      if (__agyRustivityTimer) {{ return; }}
      __agyRustivityTimer = setTimeout(function () {{
        __agyRustivityTimer = null;
        try {{ __agyPatchRustivityMenu(); }} catch (e) {{
          devlog("rustivity", "patch menu gagal: " + e);
        }}
        // Project/model RPC ikut update saat DOM berubah
        // (ganti project/model tanpa menunggu interval).
        __agyDetectProject();
        __agyDetectModel();
        __agyDetectAuth();
      }}, 80);
    }});
    var __agyRustivityStart = function () {{
      if (!document.documentElement) {{ return; }}
      __agyRustivityObserver.observe(document.documentElement,
        {{ childList: true, subtree: true, characterData: true }});
      __agyPatchRustivityMenu();
    }};
    if (document.readyState === "loading") {{
      document.addEventListener("DOMContentLoaded",
        __agyRustivityStart);
    }} else {{ __agyRustivityStart(); }}
  }}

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

  devlog("shim", "terpasang origin=" + __agyOrigin +
    " profil=" + __agyProfileSlug +
    " appVersion=" + window.__APP_CONFIG__.appVersion +
    " enginePort=" + window.__APP_CONFIG__.enginePort +
    " engineBaseUrl=" + window.__APP_CONFIG__.engineBaseUrl +
    " home=" + window.__APP_CONFIG__.home +
    " appDataDir=" + window.__APP_CONFIG__.appDataDir +
    " locale=" + window.__APP_CONFIG__.locale +
    " hostVersion=" + window.__APP_CONFIG__.hostVersion +
    " csrf=" + (__agyCsrf ? "ada(" + __agyCsrf.length + ")" : "KOSONG"));
}})();
"##,
        app_config = app_config,
        endpoints = endpoints,
        csrf = json_string(&config.csrf_token),
        home = json_string(&config.home_dir),
        appdata = json_string(&config.app_data_dir),
        host_version = env!("CARGO_PKG_VERSION"),
        integrated = config.integrated_titlebar,
        zoom_percent = config.zoom_percent,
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
            integrated_titlebar: true,
            zoom_percent: 110,
        });
        assert!(shim.contains("window.__APP_CONFIG__"));
        assert!(shim.contains("window.location.port"));
        assert!(!shim.contains("https://127.0.0.1"));
        assert!(shim.contains(r"C:\\Users\\Yoga"));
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
        // Devlog overlay + capture (v0.2.4).
        assert!(shim.contains("agyhost-devlog-btn"));
        assert!(shim.contains("agyhost-devlog-panel"));
        assert!(shim.contains("__agyDevlogToggle"));
        assert!(shim.contains("unhandledrejection"));
        assert!(shim.contains("window.addEventListener(\"error\""));
        assert!(shim.contains("fetch-gagal"));
        assert!(shim.contains("__agyPathOnly"));
        assert!(shim.contains("XMLHttpRequest.prototype.open"));
        assert!(shim.contains("cek-ui-5dtk"));
        assert!(shim.contains("Salin"));
        // Bentuk bridge resmi preload (bukti devtools LOQ v0.2.3).
        assert!(shim.contains("getItems: function"));
        // Mirror localStorage (v0.3.2): flag onboarding mungkin
        // ditulis UI ke localStorage origin-bound, bukan nativeStorage.
        assert!(shim.contains("__ls__:"));
        assert!(shim.contains("Storage.prototype.setItem"));
        assert!(shim.contains("__agyLsRestore"));
        assert!(shim.contains("localStorage-mirror"));
        assert!(shim.contains("updateItems kunci:"));
        assert!(shim.contains("getItems: "));
        assert!(shim.contains("updateItems: function"));
        assert!(shim.contains("onChanged: function"));
        assert!(shim.contains("onStateChanged: function"));
        assert!(shim.contains("getState: function"));
        assert!(shim.contains("window.nativeNotifications"));
        assert!(shim.contains("window.dialog"));
        assert!(shim.contains("__agyDialogResult"));
        assert!(shim.contains("dialog:open:"));
        assert!(shim.contains("waiter.multiple ? list : list[0]"));
        assert!(!shim.contains("__agyStub(\"dialog.showOpenDialog\""));
        assert!(shim.contains("window.deepLink"));
        assert!(shim.contains("window.electronNative"));
        assert!(shim.contains("window.agyComputerPreview"));
        // Titlebar terpadu (v0.2.6): tombol overlay, drag area kosong,
        // dblclick maximize, resize tepi.
        assert!(shim.contains("agyhost-titlebar"));
        assert!(shim.contains("agyhost-win-min"));
        assert!(shim.contains("agyhost-win-max"));
        assert!(shim.contains("agyhost-win-close"));
        assert!(shim.contains("window:drag"));
        assert!(shim.contains("window:toggleMaximize"));
        assert!(shim.contains("window:resize:"));
        assert!(shim.contains("__agyIsDragArea"));
        // Origin opaque (v0.3.6): localStorage hanya disentuh di
        // origin loopback core; halaman inline tidak boleh throw
        // SecurityError yang membunuh pemilih akun.
        assert!(shim.contains("__agyIsCoreOrigin"));
        assert!(shim.contains("__agySafeLocalStorage"));
        assert!(!shim.contains("if (window.Storage && window.localStorage)"));
        // Drag halaman inline dari area kosong + klik interaktif
        // tidak ketelan drag.
        assert!(shim.contains(".profile,#agyhost-titlebar"));
        assert!(shim.contains("#agy-update-banner"));
        assert!(shim.contains("__agySetMaximized"));
        assert!(shim.contains("var __agyIntegratedTitlebar = true;"));
        // Storage persisten host (v0.3.0): snapshot runtime, update
        // via ipc, migrasi localStorage, getItems menunggu snapshot.
        assert!(shim.contains("__agyStorageSetSnapshot"));
        assert!(shim.contains("window.__agySetStorage"));
        assert!(shim.contains("storagePending"));
        assert!(shim.contains("\"storage:\" + kind"));
        assert!(shim.contains("__agyStorageMigrateLocal"));
        assert!(shim.contains("agyhost:nativeStorage:"));
        assert!(!shim.contains("window.localStorage.setItem(__agyStorageKey"));
        // Zoom Ctrl+/Ctrl-/Ctrl+0 (v0.3.1): handler capture, numpad,
        // indikator persen, electronNative tersambung, awal 110%.
        assert!(shim.contains("var __agyZoomPercent = 110;"));
        assert!(shim.contains("key === \"Add\""));
        assert!(shim.contains("key === \"Subtract\""));
        assert!(shim.contains("__agyZoom(\"zoomIn\")"));
        assert!(shim.contains("__agyZoom(\"zoomOut\")"));
        assert!(shim.contains("__agyZoom(\"zoomReset\")"));
        assert!(shim.contains("agyhost-zoom-indicator"));
        assert!(shim.contains("window.__agySetZoom"));
        assert!(shim.contains("getZoomLevel: function () { return __agyZoomPercent / 100; }"));
        assert!(!shim.contains("electronNative.zoomIn belum didukung"));
        // Peringatan konflik conversation (v0.3.1).
        assert!(shim.contains("window.__agyHostWarn"));
        assert!(shim.contains("agyhost-conflict-warning"));
        // Browser internal/computer preview (v0.3.1): reject jujur
        // SIDECAR_MISSING, bukan resolve kosong yang bikin pane
        // hitam hang; navigate membuka browser default.
        assert!(shim.contains("__agyRejectStub"));
        assert!(shim.contains("SIDECAR_MISSING"));
        assert!(shim.contains("wcvBrowser: Object.freeze"));
        assert!(shim.contains("actuatorProxy: Object.freeze"));
        assert!(shim.contains("open: __agyRejectStub(\"agyComputerPreview.open\")"));
        assert!(shim.contains("browser internal belum didukung AgyHost"));
        // Branding Rustivity (v0.3.4): patch menu bar + dropdown
        // saja, versi host + core, Check for Updates ke host,
        // item fitur dengan aksi host.
        assert!(shim.contains("__agyPatchRustivityMenu"));
        assert!(shim.contains("MutationObserver"));
        assert!(shim.contains(r#"__agyFindMenuExact("Antigravity", 48, 320)"#));
        assert!(shim.contains(r#"__agyReplaceElText(label, "Rustivity")"#));
        assert!(shim.contains("Rustivity v\" + __agyHostVersion"));
        assert!(shim.contains("· Core "));
        assert!(shim.contains(r#"ipc("update:check")"#));
        assert!(shim.contains("agyhost-rustivity-features"));
        assert!(shim.contains("Account manager — Ctrl+Shift+A"));
        assert!(shim.contains("Zoom reset 100% — Ctrl+0"));
        assert!(shim.contains("Devlog — Ctrl+Shift+L"));
        // Menu fitur hanya item klik beraksi (v0.3.5): Mode hemat
        // RAM jadi toggle ipc, item info non-klik dibuang.
        assert!(shim.contains("Mode hemat RAM eksperimental (toggle, restart)"));
        assert!(shim.contains(r#"ipc("settings:toggleLowRam")"#));
        assert!(shim.contains("Cek update Rustivity"));
        assert!(!shim.contains("Mode hemat RAM — menu tray"));
        assert!(!shim.contains("Tray + tutup ke tray"));
        assert!(!shim.contains("Self-update dari GitHub Releases"));
        assert!(!shim.contains("Single-instance"));
        assert!(!shim.contains("Title bar terpadu"));
        assert!(!shim.contains(", null))"));
        // Anti-wipe storage (v0.3.5): clear tidak memirror hapus
        // kunci project/workspace, restore tidak menimpa kunci
        // yang baru ditulis UI.
        assert!(shim.contains("__agyLsProtected"));
        assert!(shim.contains("dilindungi dari mirror hapus"));
        assert!(shim.contains("__agyLsWritten"));
        // Discord RPC (v0.3.9): details hanya nama project dari
        // breadcrumb/title, bukan judul chat elemen aktif; state
        // model picker area input bawah.
        assert!(shim.contains("__agyDetectProject"));
        assert!(shim.contains("kandidat project"));
        assert!(shim.contains(r#"text.split(" / ")[0]"#));
        assert!(!shim.contains("[aria-current='page']"));
        assert!(shim.contains("__agyDetectModel"));
        assert!(shim.contains("rect.top > vh * 0.55"));
        assert!(shim.contains("__agyRpcDocs"));
        assert!(shim.contains("kandidat model"));
        assert!(shim.contains(r#"devlog("rpc", "model=" + best)"#));
        // Welcome login + auth UI (v0.4.2).
        assert!(shim.contains("Welcome to Rustivity"));
        assert!(shim.contains(r#"__agyElText(el) === "Welcome to Antigravity""#));
        assert!(shim.contains("__agyDetectAuth"));
        assert!(shim.contains(":signed-in:"));
        assert!(shim.contains(":login-screen"));
        // Overlay callback layar login (v0.4.5).
        assert!(shim.contains("agyhost-login-callback"));
        assert!(shim.contains("Tempel URL callback localhost"));
        assert!(shim.contains("Kirim callback"));
        assert!(shim.contains("Account manager"));
        assert!(shim.contains("__agyLoginCallbackOverlay(state === \"login-screen\")"));
        assert!(shim.contains("auth:callback:"));
        assert!(shim.contains("input.value = \"\";"));
        assert!(shim.contains(":clear"));
        assert!(shim.contains("New Conversation"));
        assert!(shim.contains("Ask anything"));
        assert!(shim.contains("appShell"));
        assert!(shim.contains("Copy sign-in link"));
    }

    #[test]
    fn shim_native_titlebar_disables_overlay() {
        let shim = build_shim(&ShimConfig {
            csrf_token: "token-123".into(),
            ide_version: "2.42.1".into(),
            home_dir: r"C:\Users\Yoga".into(),
            tmp_dir: r"C:\Temp".into(),
            app_data_dir: r"C:\Users\Yoga\.gemini\antigravity".into(),
            integrated_titlebar: false,
            zoom_percent: 100,
        });
        assert!(shim.contains("var __agyIntegratedTitlebar = false;"));
    }
}
