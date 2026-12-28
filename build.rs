fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    let source = if cfg!(feature = "demo") {
        "ui/window-prototype.slint"
    } else {
        "ui/app.slint"
    };
    slint_build::compile_with_config(source, config).unwrap();
}
