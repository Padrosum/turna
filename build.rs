fn main() {
    println!("cargo:rerun-if-changed=windows/turna.ico");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        // NativeActivity must be able to resolve every required symbol at load time.
        Ok("android") => println!("cargo:rustc-link-arg-cdylib=-Wl,--no-undefined"),
        Ok("windows") => {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("windows/turna.ico")
                .set("FileDescription", "Turna")
                .set("ProductName", "Turna");
            res.compile().unwrap();
        }
        _ => {}
    }
}
