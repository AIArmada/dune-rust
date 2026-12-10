use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    process::Command,
};

pub fn read(root: &Path, relative: &str) -> Result<Vec<u8>, String> {
    let path = crate::paths::within(root, Path::new(relative))?;
    if !fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err(format!("evidence is not a regular file: {relative}"));
    }
    fs::read(path).map_err(|error| error.to_string())
}

pub fn write(root: &Path, relative: &str, bytes: &[u8]) -> Result<(), String> {
    let path = crate::paths::within(root, Path::new(relative))?;
    fs::create_dir_all(path.parent().ok_or("evidence path has no parent")?)
        .map_err(|error| error.to_string())?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| format!("{relative}: {error}"))?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(error.to_string());
    }
    Ok(())
}

pub(crate) fn process_detail(program: &str, output: &std::process::Output) -> String {
    let bytes = &output.stderr;
    let tail = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(4096)..]);
    if tail.trim().is_empty() {
        format!("{program} exited with {}", output.status)
    } else {
        format!("{program} exited with {}: {}", output.status, tail.trim())
    }
}

pub fn capture(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(process_detail(&format!("{command:?}"), &output));
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn revision(root: &Path) -> Result<String, String> {
    let status = capture(
        Command::new("git")
            .args(["status", "--porcelain", "--untracked-files=all", "--", "."])
            .current_dir(root),
    )?;
    if !status.trim().is_empty() {
        return Err("evidence requires a clean Git workspace (including untracked files)".into());
    }
    let revision = capture(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(root),
    )?
    .trim()
    .to_owned();
    if !matches!(revision.len(), 40 | 64) || !revision.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("invalid Git revision".into());
    }
    Ok(revision)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_standard_vector() {
        assert_eq!(
            digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
