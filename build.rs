fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Port Cleaner");
        res.set("FileDescription", "Port Cleaner - GTA VI port & launcher leftover cleaner");
        res.set("CompanyName", "Techno Afandi");
        res.set("LegalCopyright", "Techno Afandi - https://technoafandi.com/");
        if let Err(e) = res.compile() {
            println!("cargo:warning=exe icon not embedded: {e}");
        }
    }
}
