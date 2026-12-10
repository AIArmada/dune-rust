use std::{
    fs,
    path::{Component, Path, PathBuf},
};

pub fn is_indirection(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

#[cfg(windows)]
fn ordinary_disk_path(path: &Path) -> Option<PathBuf> {
    use std::path::Prefix;
    let mut components = path.components();
    let Component::Prefix(prefix) = components.next()? else {
        return None;
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive.to_ascii_uppercase(),
        _ => return None,
    };
    if components.next()? != Component::RootDir {
        return None;
    }
    let mut normalized = PathBuf::from(format!("{}:\\", char::from(drive)));
    for component in components {
        let Component::Normal(name) = component else {
            return None;
        };
        normalized.push(name);
    }
    Some(normalized)
}

pub fn relative_to(root: &Path, path: &Path) -> Result<PathBuf, String> {
    if let Ok(relative) = path.strip_prefix(root)
        && relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Ok(relative.to_owned());
    }
    #[cfg(windows)]
    if let (Some(root), Some(path)) = (ordinary_disk_path(root), ordinary_disk_path(path))
        && let Ok(relative) = path.strip_prefix(root)
    {
        return Ok(relative.to_owned());
    }
    Err(format!("{} escapes {}", path.display(), root.display()))
}

fn reject_symlink(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if is_indirection(&meta) => Err(format!("symlink {}", path.display())),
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

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn relative_paths_accept_only_equivalent_windows_disk_prefixes() {
        let root = Path::new(r"D:\work\target");
        assert_eq!(
            relative_to(root, Path::new(r"\\?\d:\work\target\build\out")).unwrap(),
            PathBuf::from(r"build\out")
        );
        assert!(relative_to(root, Path::new(r"\\?\D:\work\outside\out")).is_err());
        assert!(relative_to(root, Path::new(r"\\?\E:\work\target\out")).is_err());
        assert!(relative_to(root, Path::new(r"\\?\D:\work\target\..\outside")).is_err());
        assert!(relative_to(root, Path::new(r"D:\work\target\..\outside")).is_err());
    }
}
