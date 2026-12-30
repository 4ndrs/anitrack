fn main() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    println!("cargo:rerun-if-env-changed=ANITRACK_SIGNIN_PUBLIC_KEY");
    if let Some(key) = std::env::var_os("ANITRACK_SIGNIN_PUBLIC_KEY") {
        assert!(
            key.to_str()
                .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
                .is_some_and(|b| b.len() == 32),
            "ANITRACK_SIGNIN_PUBLIC_KEY must encode 32 bytes as unpadded base64url"
        );
    }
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
