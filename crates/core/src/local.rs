//! Files on this computer. Every function blocks.

use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use crate::{
    Error, Result,
    entry::{self, Entry, Kind, Listing},
    paths,
};

/// Lists a directory. An empty path means the home directory.
pub fn list(path: &str) -> Result<Listing> {
    let requested = paths::expand_home(if path.is_empty() { "~" } else { path });
    let directory = simplified(
        requested
            .canonicalize()
            .map_err(|error| Error::from_io(&error, &requested))?,
    );
    let failed = |error: std::io::Error| Error::from_io(&error, &directory);
    let mut entries = fs::read_dir(&directory)
        .map_err(failed)?
        // A file that disappears while listing is not worth failing for.
        .filter_map(|item| describe(&item.ok()?).ok())
        .collect::<Vec<_>>();
    entry::sort(&mut entries);
    Ok(Listing {
        parent: directory.parent().map(|path| path.display().to_string()),
        path: directory.display().to_string(),
        entries,
        free_bytes: None,
    })
}

/// Lists the volumes of this computer.
#[must_use]
pub fn roots() -> Vec<String> {
    if cfg!(windows) {
        ('A'..='Z')
            .map(|letter| format!("{letter}:\\"))
            .filter(|root| Path::new(root).exists())
            .collect()
    } else {
        vec!["/".to_owned()]
    }
}

/// Creates a directory.
pub fn create_directory(directory: &str, name: &str) -> Result<()> {
    let path = paths::join_local(Path::new(directory), name)?;
    fs::create_dir(&path).map_err(|error| Error::from_io(&error, &path))
}

/// Renames an entry inside its directory, without replacing another one.
pub fn rename(directory: &str, from: &str, to: &str) -> Result<()> {
    let source = Path::new(directory).join(from);
    let target = paths::join_local(Path::new(directory), to)?;
    let only_case_changes = from.to_lowercase() == to.to_lowercase();
    if !only_case_changes && target.symlink_metadata().is_ok() {
        return Err(Error::AlreadyExists(to.to_owned()));
    }
    fs::rename(&source, &target).map_err(|error| Error::from_io(&error, &source))
}

/// Moves entries to the recycle bin.
pub fn delete(directory: &str, names: &[String]) -> Result<()> {
    let targets = names
        .iter()
        .map(|name| paths::join_local(Path::new(directory), name))
        .collect::<Result<Vec<PathBuf>>>()?;
    trash::delete_all(targets).map_err(|error| Error::Io(error.to_string()))
}

fn describe(item: &fs::DirEntry) -> std::io::Result<Entry> {
    let own = item.metadata()?;
    let link = own.file_type().is_symlink();
    let target = if link {
        fs::metadata(item.path()).ok()
    } else {
        Some(own.clone())
    };
    let kind = match &target {
        Some(metadata) if metadata.is_dir() => Kind::Directory,
        Some(metadata) if metadata.is_file() => Kind::File,
        _ => Kind::Other,
    };
    let name = item.file_name().to_string_lossy().into_owned();
    let metadata = target.as_ref().unwrap_or(&own);
    Ok(Entry {
        hidden: name.starts_with('.') || has_hidden_attribute(&own),
        name,
        kind,
        link,
        size: if kind == Kind::File {
            metadata.len()
        } else {
            0
        },
        modified: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|age| age.as_secs()),
        mode: None,
    })
}

#[cfg(windows)]
fn has_hidden_attribute(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(not(windows))]
fn has_hidden_attribute(_metadata: &fs::Metadata) -> bool {
    false
}

/// Drops the `\\?\` prefix Windows adds to canonical paths.
fn simplified(path: PathBuf) -> PathBuf {
    if !cfg!(windows) {
        return path;
    }
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.starts_with("UNC\\") => PathBuf::from(format!(r"\\{}", &rest[4..])),
        Some(rest) => PathBuf::from(rest),
        None => path,
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn list_should_put_directories_first() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("a.txt"), "hello").unwrap();
        fs::create_dir(directory.path().join("z")).unwrap();
        let listing = list(directory.path().to_str().unwrap()).unwrap();
        let names: Vec<_> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["z", "a.txt"]);
    }

    #[test]
    fn rename_should_not_replace_an_existing_file() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("a"), "a").unwrap();
        fs::write(directory.path().join("b"), "b").unwrap();
        let result = rename(directory.path().to_str().unwrap(), "a", "b");
        assert!(matches!(result, Err(Error::AlreadyExists(_))));
    }
}
