use pumpkin_hybrid_compat::{Result, content_host};
use std::{
    fs::File,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) fn verify(binary: &Path) -> Result<()> {
    let expected = content_host::identity(content_host::MINECRAFT, content_host::JAVA_PROTOCOL);
    let incompatible = |reason: &str| {
        format!(
            "Host de contenido incompatible en {} ({reason}). Se esperaba {expected}. Construye el host con tools/build-content-host.sh de esta revisión.",
            binary.display()
        )
    };
    let scratch = tempfile::tempdir()?;
    let reply = scratch.path().join("host-info");
    let output = File::create(&reply)?;
    // Stock Pumpkin recognizes --init-settings and exits in the temporary directory.
    let mut probe = Command::new(binary)
        .args([content_host::INFO_ARG, "--init-settings"])
        .current_dir(scratch.path())
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| incompatible(&error.to_string()))?;

    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = probe.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = probe.kill();
            probe.wait()?;
            return Err(incompatible("el host no respondió en cinco segundos").into());
        }
        thread::sleep(Duration::from_millis(5));
    };
    let mut observed = Vec::new();
    File::open(reply)?.take(128).read_to_end(&mut observed)?;
    if status.success() && observed.strip_suffix(b"\n") == Some(expected.as_bytes()) {
        return Ok(());
    }
    Err(incompatible(&format!(
        "{status}, respuesta {:?}",
        String::from_utf8_lossy(&observed)
    ))
    .into())
}
