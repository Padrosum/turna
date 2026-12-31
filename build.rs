fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // NativeActivity must be able to resolve every required symbol at load time.
        println!("cargo:rustc-link-arg-cdylib=-Wl,--no-undefined");
    }
}
