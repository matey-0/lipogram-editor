use gtk::glib;
use gtk::glib::KeyFile;
use std::fs;
use std::path::{Path, PathBuf};

const GROUP: &str = "state";
const CONFIG_FILE: &str = "config.ini";
const APP_DIR: &str = "lipogram-editor";

#[derive(Clone, Debug)]
pub struct Config {
    pub window_width: i32,
    pub window_height: i32,
    pub maximized: bool,
    pub last_file: Option<PathBuf>,
    pub recent: Vec<PathBuf>,
    pub forbidden: String,
    pub block_mode: bool,
    pub autosave: bool,
    pub font_size: i32,
    pub backup_retention: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            window_width: 820,
            window_height: 620,
            maximized: false,
            last_file: None,
            recent: Vec::new(),
            forbidden: String::new(),
            block_mode: false,
            autosave: true,
            font_size: 16,
            backup_retention: 20,
        }
    }
}

impl Config {
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        let mut config = Self::default();
        let key_file = KeyFile::new();
        if key_file
            .load_from_file(path, glib::KeyFileFlags::NONE)
            .is_err()
        {
            return config;
        }

        if let Ok(value) = key_file.integer(GROUP, "window-width") {
            config.window_width = value.max(400);
        }
        if let Ok(value) = key_file.integer(GROUP, "window-height") {
            config.window_height = value.max(300);
        }
        if let Ok(value) = key_file.boolean(GROUP, "maximized") {
            config.maximized = value;
        }
        if let Ok(value) = key_file.string(GROUP, "last-file") {
            let value = value.to_string();
            if !value.is_empty() {
                config.last_file = Some(PathBuf::from(value));
            }
        }
        if let Ok(value) = key_file.string(GROUP, "recent") {
            config.recent = value
                .to_string()
                .lines()
                .filter(|line| !line.is_empty())
                .map(PathBuf::from)
                .take(8)
                .collect();
        }
        if let Ok(value) = key_file.string(GROUP, "forbidden") {
            config.forbidden = value.to_string();
        }
        if let Ok(value) = key_file.boolean(GROUP, "block-mode") {
            config.block_mode = value;
        }
        if let Ok(value) = key_file.boolean(GROUP, "autosave") {
            config.autosave = value;
        }
        if let Ok(value) = key_file.integer(GROUP, "font-size") {
            config.font_size = value.clamp(10, 36);
        }
        if let Ok(value) = key_file.integer(GROUP, "backup-retention") {
            config.backup_retention = value.clamp(1, 100) as usize;
        }

        config
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Err(error) = self.save_to(&path) {
            eprintln!("could not save config to {}: {error}", path.display());
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }

        let key_file = KeyFile::new();
        key_file.set_integer(GROUP, "window-width", self.window_width);
        key_file.set_integer(GROUP, "window-height", self.window_height);
        key_file.set_boolean(GROUP, "maximized", self.maximized);
        key_file.set_string(
            GROUP,
            "last-file",
            &self
                .last_file
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        let recent = self
            .recent
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        key_file.set_string(GROUP, "recent", &recent);
        key_file.set_string(GROUP, "forbidden", &self.forbidden);
        key_file.set_boolean(GROUP, "block-mode", self.block_mode);
        key_file.set_boolean(GROUP, "autosave", self.autosave);
        key_file.set_integer(GROUP, "font-size", self.font_size);
        key_file.set_integer(GROUP, "backup-retention", self.backup_retention as i32);

        key_file
            .save_to_file(path)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))
    }

    pub fn path() -> PathBuf {
        glib::user_config_dir().join(APP_DIR).join(CONFIG_FILE)
    }

    pub fn data_dir() -> PathBuf {
        glib::user_data_dir().join(APP_DIR)
    }

    pub fn backup_dir() -> PathBuf {
        Self::data_dir().join("backups")
    }

    pub fn recovery_dir() -> PathBuf {
        Self::data_dir().join("recovery")
    }

    pub fn recovery_path() -> PathBuf {
        Self::recovery_dir().join("draft.txt")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join(format!(
                "lipogram-config-test-{}-{nanos}",
                std::process::id()
            ))
            .join(name)
    }

    #[test]
    fn round_trip() {
        let path = temp_path("config.ini");
        let config = Config {
            window_width: 900,
            window_height: 700,
            maximized: true,
            last_file: Some(PathBuf::from("/tmp/example.txt")),
            recent: vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")],
            forbidden: "e, t".into(),
            block_mode: true,
            autosave: false,
            font_size: 20,
            backup_retention: 5,
        };

        config.save_to(&path).unwrap();
        let loaded = Config::load_from(&path);

        assert_eq!(loaded.window_width, 900);
        assert_eq!(loaded.window_height, 700);
        assert!(loaded.maximized);
        assert_eq!(loaded.last_file, Some(PathBuf::from("/tmp/example.txt")));
        assert_eq!(loaded.recent.len(), 2);
        assert_eq!(loaded.forbidden, "e, t");
        assert!(loaded.block_mode);
        assert!(!loaded.autosave);
        assert_eq!(loaded.font_size, 20);
        assert_eq!(loaded.backup_retention, 5);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn missing_file_returns_defaults() {
        let loaded = Config::load_from(Path::new("/definitely/not/a/config.ini"));
        assert_eq!(loaded.window_width, 820);
        assert!(loaded.autosave);
        assert_eq!(loaded.font_size, 16);
    }
}
