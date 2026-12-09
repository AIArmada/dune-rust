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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn rejects_symlink_components_and_parent_traversal() {
        let root = std::env::temp_dir().join(format!("dune-path-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let outside = root.join("outside");
        fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("alias")).unwrap();
        let results = [
            within(&root, Path::new("alias/source.rs")).is_err(),
            within(&root, Path::new("../outside.rs")).is_err(),
            within(&root, Path::new("outside/source.rs")).is_ok(),
        ];
        fs::remove_dir_all(root).unwrap();
        assert_eq!(results, [true; 3]);
    }
}
