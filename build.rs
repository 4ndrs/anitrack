fn main() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    // Keep source builds and packaged clients on the same trusted reply key.
    let key = include_str!("src/signin/production.pub").trim();
    assert!(
        URL_SAFE_NO_PAD
            .decode(key)
            .is_ok_and(|bytes| bytes.len() == 32),
        "The sign-in public key must encode 32 bytes as unpadded base64url"
    );
    println!("cargo:rustc-env=ANITRACK_SIGNIN_PUBLIC_KEY={key}");
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/signin/wake.m");
        cc::Build::new()
            .file("src/signin/wake.m")
            .flag("-fobjc-arc")
            .compile("signin_wake");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/app.slint", config).unwrap();
}
