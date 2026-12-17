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

const TEST_OUTPUT_TAIL_BYTES: usize = 4096;

pub(crate) fn test_failure_detail(
    program: &str,
    status: &str,
    stdout: &[u8],
    stderr: &[u8],
) -> String {
    let mut detail = format!("{program} exited with {status}");
    for (label, bytes) in [("stdout", stdout), ("stderr", stderr)] {
        let tail =
            String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(TEST_OUTPUT_TAIL_BYTES)..]);
        let tail = tail.trim();
        if tail.is_empty() {
            continue;
        }
        detail.push_str(&format!("\n{label} tail"));
        if bytes.len() > TEST_OUTPUT_TAIL_BYTES {
            detail.push_str(&format!(
                " (truncated: showing last {TEST_OUTPUT_TAIL_BYTES} of {} bytes)",
                bytes.len()
            ));
        }
        detail.push_str(&format!(":\n{tail}"));
    }
    detail
}

pub(crate) fn capture_test_output(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(test_failure_detail(
            &format!("{command:?}"),
            &output.status.to_string(),
            &output.stdout,
            &output.stderr,
        ));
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

    #[test]
    fn test_failure_detail_includes_stdout_libtest_failure() {
        let stdout = "running 1 test\ntest failing_case ... FAILED\n---- failing_case stdout ----\nthread 'failing_case' panicked at src/lib.rs:2:5:\nassertion failed\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n";
        let detail = test_failure_detail("prog", "exit status: 101", stdout.as_bytes(), b"");
        assert!(
            detail.contains("prog exited with exit status: 101"),
            "{detail}"
        );
        assert!(detail.contains("stdout tail"), "{detail}");
        assert!(detail.contains("test failing_case ... FAILED"), "{detail}");
        assert!(
            detail.contains("thread 'failing_case' panicked"),
            "{detail}"
        );
        assert!(!detail.contains("stderr"), "{detail}");
    }

    #[test]
    fn test_failure_detail_includes_stderr_only() {
        let stderr = "compiler error: unresolved name\n";
        let detail = test_failure_detail("prog", "exit status: 101", b"", stderr.as_bytes());
        assert!(
            detail.contains("prog exited with exit status: 101"),
            "{detail}"
        );
        assert!(detail.contains("stderr tail"), "{detail}");
        assert!(
            detail.contains("compiler error: unresolved name"),
            "{detail}"
        );
        assert!(!detail.contains("stdout"), "{detail}");
    }

    #[test]
    fn test_failure_detail_includes_both_streams() {
        let out = "test both_case ... FAILED\n";
        let err = "diagnostic from stderr\n";
        let detail =
            test_failure_detail("prog", "exit status: 101", out.as_bytes(), err.as_bytes());
        assert!(detail.contains("stdout tail"), "{detail}");
        assert!(detail.contains("test both_case ... FAILED"), "{detail}");
        assert!(detail.contains("stderr tail"), "{detail}");
        assert!(detail.contains("diagnostic from stderr"), "{detail}");
    }

    #[test]
    fn test_failure_detail_empty_streams_has_no_sections() {
        let detail = test_failure_detail("prog", "exit status: 101", b"", b"");
        assert_eq!(detail, "prog exited with exit status: 101");
    }

    #[test]
    fn test_failure_detail_truncates_both_streams_with_marker() {
        let mut stdout = b"early-marker".to_vec();
        stdout.resize(5000, b'x');
        stdout.extend_from_slice(b"\ntest late_failure ... FAILED\n");
        stdout.extend_from_slice(b"thread 'late_failure' panicked\n");
        let mut stderr = b"early stderr marker".to_vec();
        stderr.resize(5000, b'y');
        stderr.extend_from_slice(b"\nstderr late suffix\n");
        let detail = test_failure_detail("prog", "exit status: 101", &stdout, &stderr);
        assert!(detail.contains("truncated: showing last 4096"), "{detail}");
        assert!(detail.contains("test late_failure ... FAILED"), "{detail}");
        assert!(
            detail.contains("thread 'late_failure' panicked"),
            "{detail}"
        );
        assert!(detail.contains("stderr late suffix"), "{detail}");
        assert!(!detail.contains("early-marker"), "{detail}");
        assert!(!detail.contains("early stderr marker"), "{detail}");
    }

    #[test]
    fn test_failure_detail_handles_invalid_utf8_lossily() {
        let mut stdout = vec![0xff, 0xfe];
        stdout.extend_from_slice(b"test bad_utf8 ... FAILED\n");
        let mut stderr = vec![0x80];
        stderr.extend_from_slice(b"invalid stderr bytes\n");
        let detail = test_failure_detail("prog", "exit status: 101", &stdout, &stderr);
        assert!(detail.contains("test bad_utf8 ... FAILED"), "{detail}");
        assert!(detail.contains("invalid stderr bytes"), "{detail}");
        assert!(detail.contains('\u{fffd}'), "{detail}");
    }

    #[test]
    fn child_marker_emitter() {
        match std::env::var("DUNE_TEST_CAPTURE_CHILD").as_deref() {
            Ok("fail") => {
                println!("test spawned_failure ... FAILED");
                println!("thread 'spawned_failure' panicked at src/lib.rs:1:1:");
                eprintln!("spawned stderr diagnostic");
                std::process::exit(101);
            }
            Ok("succeed") => println!("spawned success marker"),
            _ => {}
        }
    }

    #[test]
    fn test_capture_reports_spawned_child_failure() {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args(["child_marker_emitter", "--nocapture"]);
        command.env("DUNE_TEST_CAPTURE_CHILD", "fail");
        let error = capture_test_output(&mut command).unwrap_err();
        let status_line = error.lines().next().unwrap_or_default();
        assert!(
            status_line.ends_with("exited with exit status: 101")
                || status_line.ends_with("exited with exit code: 101"),
            "{error}"
        );
        assert!(error.contains("stdout tail"), "{error}");
        assert!(error.contains("spawned_failure ... FAILED"), "{error}");
        assert!(error.contains("panicked"), "{error}");
        assert!(error.contains("stderr tail"), "{error}");
        assert!(error.contains("spawned stderr diagnostic"), "{error}");
    }

    #[test]
    fn test_capture_returns_spawned_child_success_stdout() {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args(["child_marker_emitter", "--nocapture"]);
        command.env("DUNE_TEST_CAPTURE_CHILD", "succeed");
        let stdout = capture_test_output(&mut command).unwrap();
        assert!(stdout.contains("spawned success marker"), "{stdout}");
        assert!(stdout.contains("1 passed"), "{stdout}");
    }
}
