fn main() {
    #[cfg(all(feature = "signin-trial", target_os = "macos"))]
    {
        println!("cargo:rerun-if-changed=src/signin/wake.m");
        cc::Build::new()
            .file("src/signin/wake.m")
            .flag("-fobjc-arc")
            .compile("trial_wake");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/app.slint", config).unwrap();
}
