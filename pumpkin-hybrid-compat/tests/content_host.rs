#![cfg(target_os = "linux")]

use pumpkin_hybrid_compat::content_host::CONTRACT;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Output},
};

fn launch_with(script: &str) -> (tempfile::TempDir, Output) {
    let scratch = tempfile::tempdir().unwrap();
    let instance = scratch.path().join("instance");
    fs::create_dir(&instance).unwrap();
    fs::write(instance.join("keep.txt"), "world marker").unwrap();
    let host = scratch.path().join("host");
    fs::write(&host, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&host, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pumpkin-hybrid-compat"))
        .args(["run-content-aot"])
        .arg(instance)
        .arg(host)
        .arg("25593")
        .env("PATH", "")
        .output()
        .unwrap();
    (scratch, output)
}

#[test]
fn rejects_unrecognized_host_before_it_can_write_to_the_instance() {
    let (scratch, output) = launch_with("printf 'unexpected write' > opened\nprintf 'Pumpkin\\n'");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Host de contenido incompatible"),
        "{output:?}"
    );
    let instance = scratch.path().join("instance");
    assert_eq!(
        fs::read_to_string(instance.join("keep.txt")).unwrap(),
        "world marker"
    );
    assert!(!instance.join("opened").exists());
    assert_eq!(fs::read_dir(instance).unwrap().count(), 1);
}

#[test]
fn refuses_a_wrong_protocol_or_unsuccessful_probe_even_with_a_banner() {
    for script in [
        format!(
            "printf 'pumpkin-hybrid-content-host {} 26.3 777\\n'",
            CONTRACT - 1
        ),
        format!("printf 'pumpkin-hybrid-content-host {CONTRACT} 26.3 776\\n'"),
        format!("printf 'pumpkin-hybrid-content-host {CONTRACT} 26.3 777\\n'; exit 1"),
    ] {
        let (scratch, output) = launch_with(&script);
        assert!(!output.status.success(), "{script}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("Host de contenido incompatible"));
        assert_eq!(
            fs::read_dir(scratch.path().join("instance"))
                .unwrap()
                .count(),
            1
        );
    }
}

#[test]
fn launches_a_compatible_host_with_the_original_arguments() {
    let (scratch, output) = launch_with(&format!(
        r#"if [ "$1" = "--content-host-info" ]; then
    test "$2" = "--init-settings" || exit 2
    test ! -e keep.txt || exit 3
    printf 'pumpkin-hybrid-content-host {CONTRACT} 26.3 777\n'
else
    printf '%s\n' "$@" > received
fi"#,
    ));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(scratch.path().join("instance/received")).unwrap(),
        "--no-cooking-pot\n--play\n--serve\n25593\n",
    );
}

#[test]
fn worldgen_recipe_rejects_mixed_installation_options_before_writing() {
    let scratch = tempfile::tempdir().unwrap();
    let instance = scratch.path().join("instance");
    for options in [
        ["--worldgen", "--forge"],
        ["--worldgen", "--neoforge"],
        ["--worldgen", "--mining-dimensions"],
        ["--worldgen", "--teleport-commands"],
        ["--worldgen", "--worldgen"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_pumpkin-hybrid-compat"))
            .arg("prepare-content-aot")
            .arg(&instance)
            .args(options)
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(!result.status.success(), "{options:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains(" | --worldgen]"));
        assert!(!instance.exists(), "{options:?}");
    }
}

#[test]
fn worldgen_recipe_does_not_publish_an_unverified_download() {
    let scratch = tempfile::tempdir().unwrap();
    let instance = scratch.path().join("instance");
    fs::create_dir(&instance).unwrap();
    fs::write(instance.join("keep.txt"), "existing setup").unwrap();
    let curl = scratch.path().join("curl");
    fs::write(
        &curl,
        "#!/bin/sh\nwhile [ \"$1\" != --output ]; do shift; done\nprintf tampered > \"$2\"\n",
    )
    .unwrap();
    fs::set_permissions(&curl, fs::Permissions::from_mode(0o700)).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pumpkin-hybrid-compat"))
        .arg("prepare-content-aot")
        .arg(&instance)
        .args(["--worldgen", "--command-blocker"])
        .env("PATH", scratch.path())
        .output()
        .unwrap();
    assert!(!result.status.success(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stderr).contains("SHA-256 incorrecto"));
    assert_eq!(
        fs::read_to_string(instance.join("keep.txt")).unwrap(),
        "existing setup"
    );
    assert_eq!(fs::read_dir(&instance).unwrap().count(), 1);
}
