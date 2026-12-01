use gtk::glib;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub fn now_string(format: &str) -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|date_time| date_time.format(format).ok())
        .map(|value| value.to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

pub fn time_label() -> String {
    now_string("%H:%M")
}

pub fn mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub fn absolute(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| {
        format!(
            "Could not open {}:\n{error}\n\nOnly UTF-8 text files are supported.",
            path.display()
        )
    })
}

/// Writes to a temporary file in the destination directory, flushes it to
/// disk, and only then renames it over the target. A crash can leave a stale
/// temp file behind, but it cannot truncate the original document.
pub fn atomic_write(path: &Path, contents: &str) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("No file name was given.".to_string());
    }
    if path.is_dir() {
        return Err(format!("{} is a directory.", path.display()));
    }

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("Cannot create {}: {error}", parent.display()))?;

    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lipogram.txt".to_string());
    let temp = parent.join(format!(".{name}.tmp-{}", std::process::id()));

    let write_result = (|| -> Result<(), String> {
        let mut file = fs::File::create(&temp)
            .map_err(|error| format!("Cannot create {}: {error}", temp.display()))?;
        file.write_all(contents.as_bytes())
            .map_err(|error| format!("Cannot write {}: {error}", temp.display()))?;
        file.sync_all()
            .map_err(|error| format!("Cannot flush {}: {error}", temp.display()))?;
        // Keep the permissions of the file we are replacing instead of falling
        // back to the process umask.
        if let Ok(meta) = fs::metadata(path) {
            fs::set_permissions(&temp, meta.permissions())
                .map_err(|error| format!("Cannot set permissions: {error}"))?;
        }
        Ok(())
    })();

    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }

    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("Cannot replace {}: {error}", path.display())
    })
}

/// Copies an existing file into the backup directory with a timestamped name.
/// Backup failures are reported but never prevent the actual save.
pub fn backup_file(
    path: &Path,
    backup_dir: &Path,
    retention: usize,
) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }

    fs::create_dir_all(backup_dir)
        .map_err(|error| format!("Cannot create {}: {error}", backup_dir.display()))?;

    let name = file_name(path);
    let timestamp = now_string("%Y%m%d-%H%M%S");
    let mut backup = backup_dir.join(format!("{name}.{timestamp}.bak"));
    let mut counter = 1;
    while backup.exists() {
        backup = backup_dir.join(format!("{name}.{timestamp}-{counter}.bak"));
        counter += 1;
    }

    fs::copy(path, &backup)
        .map_err(|error| format!("Cannot create {}: {error}", backup.display()))?;
    prune_backups(backup_dir, &name, retention.max(1));

    Ok(Some(backup))
}

fn prune_backups(backup_dir: &Path, name: &str, retention: usize) {
    let prefix = format!("{name}.");
    let mut backups: Vec<PathBuf> = fs::read_dir(backup_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .map(|file_name| file_name.to_string_lossy().starts_with(&prefix))
                .unwrap_or(false)
        })
        .collect();

    backups.sort();
    if backups.len() > retention {
        for path in &backups[..backups.len() - retention] {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "lipogram-document-test-{}-{nanos}-{label}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn atomic_write_creates_and_replaces() {
        let dir = temp_dir("write");
        let path = dir.join("note.txt");

        atomic_write(&path, "first").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");

        atomic_write(&path, "second").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_keeps_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = temp_dir("permissions");
        let path = dir.join("secret.txt");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

        atomic_write(&path, "new").unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_copies_previous_contents() {
        let dir = temp_dir("backup");
        let path = dir.join("note.txt");
        let backups = dir.join("backups");
        fs::write(&path, "old").unwrap();

        let backup = backup_file(&path, &backups, 20).unwrap().unwrap();
        assert!(backup.exists());
        assert_eq!(fs::read_to_string(&backup).unwrap(), "old");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_retention_removes_oldest() {
        let dir = temp_dir("retention");
        let path = dir.join("note.txt");
        let backups = dir.join("backups");
        fs::write(&path, "old").unwrap();

        for index in 0..4 {
            fs::create_dir_all(&backups).unwrap();
            fs::write(
                backups.join(format!("note.txt.2026010{index}-000000.bak")),
                "old",
            )
            .unwrap();
        }

        backup_file(&path, &backups, 2).unwrap();

        let count = fs::read_dir(&backups).unwrap().count();
        assert_eq!(count, 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
