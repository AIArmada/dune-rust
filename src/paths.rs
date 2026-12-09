use std::{
    fs,
    path::{Component, Path, PathBuf},
};

fn reject_symlink(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(format!("symlink {}", path.display())),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

pub fn within(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    reject_symlink(root)?;
    let mut path = root.to_owned();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(format!("invalid relative path {}", relative.display()));
        };
        path.push(name);
        reject_symlink(&path)?;
    }
    Ok(path)
}
