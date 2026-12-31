fn main() {
    #[cfg(windows)]
    {
        let icon = std::path::Path::new("icons/icon.ico");
        if icon.exists() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("icons/icon.ico");
            res.set("ProductName", "Ombak");
            res.set("FileDescription", "Ombak — pemutar Spotify native Rust");
            let _ = res.compile();
        }
    }
    println!("cargo:rerun-if-changed=icons/icon.ico");
}
