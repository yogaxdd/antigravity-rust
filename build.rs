fn main() {
    // Ikon exe Windows (assets/icon.ico, logo kiriman pemilik repo di atas latar merah api). Di platform
    // lain build.rs ini no-op.
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Antigravity (AgyHost Rust)");
        res.set("FileDescription", "Host Rust ringan untuk core Antigravity");
        if let Err(e) = res.compile() {
            // Ikon gagal tidak boleh mematahkan build host-nya.
            println!("cargo:warning=winresource gagal, exe tanpa ikon: {e}");
        }
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
}
