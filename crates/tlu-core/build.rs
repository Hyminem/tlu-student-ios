fn main() {
    println!("cargo:rerun-if-changed=src/ios_notifications.m");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "ios" {
        cc::Build::new()
            .file("src/ios_notifications.m")
            .flag("-fobjc-arc")
            .compile("tlu_ios_notifications");

        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
    }
}
