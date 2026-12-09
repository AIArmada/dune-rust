use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    process::Command,
};

pub fn read(root: &Path, relative: &str) -> Result<Vec<u8>, String> {
    let path = crate::paths::within(root, Path::new(relative))?;
    if !fs::metadata(&path).map_err(|error| error.to_string())?.is_file() {
        return Err(format!("evidence is not a regular file: {relative}"));
    }
    fs::read(path).map_err(|error| error.to_string())
}

pub fn write(root: &Path, relative: &str, bytes: &[u8]) -> Result<(), String> {
    let path = crate::paths::within(root, Path::new(relative))?;
    fs::create_dir_all(path.parent().ok_or("evidence path has no parent")?).map_err(|error| error.to_string())?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(&path).map_err(|error| format!("{relative}: {error}"))?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(error.to_string());
    }
    Ok(())
}

pub fn capture(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!("{command:?}: {}\n{}\n{}", output.status, String::from_utf8_lossy(&output.stderr), String::from_utf8_lossy(&output.stdout)));
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}
