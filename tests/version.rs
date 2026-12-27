use std::process::Command;

#[test]
fn version_flags_print_one_line_without_a_display() {
    for flag in ["-v", "--version"] {
        let output = Command::new(env!("CARGO_BIN_EXE_anitrack"))
            .arg(flag)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .unwrap();

        assert!(output.status.success(), "{flag}: {output:?}");
        assert_eq!(
            output.stdout,
            format!("AniTrack {}\n", env!("CARGO_PKG_VERSION")).as_bytes(),
            "{flag}"
        );
    }
}
