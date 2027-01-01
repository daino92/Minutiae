//! Settings and folders of the application.
//!
//! ```toml
//! [storage]
//! folder = "~/Documents/Meetings"   # default: meetings in the data folder
//!
//! [whisper]
//! model = "/path/to/ggml-small.bin" # default: models/ggml-small.bin in the data folder
//! language = "el"                   # default: "auto"
//!
//! [llm]
//! url = "http://localhost:11434/v1"
//! model = "gemma3:4b"
//! ```

use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use directories::{BaseDirs, ProjectDirs};
use serde::Deserialize;
use toml_edit::DocumentMut;

use crate::{
    Error, Result,
    llm::{LlmConfig, Secret},
    store::write_file,
    transcribe::Language,
};

/// Overrides `llm.api_key`.
pub const API_KEY_VARIABLE: &str = "MINUTIAE_LLM_API_KEY";

/// The contents of `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Where meetings are kept.
    pub storage: StorageConfig,
    /// Transcription.
    pub whisper: WhisperConfig,
    /// Summaries. Without it, meetings can only be transcribed.
    pub llm: Option<LlmConfig>,
}

/// Storage settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StorageConfig {
    /// Folder of all meetings: a full path, or one that starts with `~/`.
    pub folder: Option<PathBuf>,
}

/// Transcription settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WhisperConfig {
    /// Model file.
    pub model: Option<PathBuf>,
    /// Language code or `auto`.
    pub language: Option<String>,
}

impl Config {
    /// Reads the settings. A missing file means the defaults.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read or has invalid contents.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Error::io(path)(error)),
        };
        // The full error would quote the line, which could hold the key.
        let mut config: Self = toml::from_str(&text).map_err(|error| Error::Config {
            path: path.to_owned(),
            message: error.message().to_owned(),
        })?;
        if let (Some(llm), Ok(key)) = (&mut config.llm, env::var(API_KEY_VARIABLE)) {
            llm.api_key = Some(Secret::new(key));
        }
        Ok(config)
    }

    /// Changes the folder of all meetings in the settings file. Everything else
    /// in it, comments included, stays as it is.
    ///
    /// # Errors
    ///
    /// Fails if the file is invalid or cannot be written, or if the name of the
    /// folder is not valid text.
    pub fn set_folder(path: &Path, folder: &Path) -> Result<()> {
        let folder = folder.to_str().ok_or_else(|| Error::Config {
            path: path.to_owned(),
            message: "the folder name is not valid text".to_owned(),
        })?;
        Self::set(path, "storage", "folder", folder)
    }

    /// Changes the language of the meetings, like [`set_folder`](Self::set_folder).
    ///
    /// # Errors
    ///
    /// Fails if the file is invalid or cannot be written.
    pub fn set_language(path: &Path, language: &Language) -> Result<()> {
        Self::set(path, "whisper", "language", language.as_str())
    }

    fn set(path: &Path, section: &str, key: &str, new: &str) -> Result<()> {
        let invalid = |message: String| Error::Config {
            path: path.to_owned(),
            message,
        };
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Error::io(path)(error)),
        };
        let mut document: DocumentMut = text
            .parse()
            .map_err(|error: toml_edit::TomlError| invalid(error.message().to_owned()))?;
        document
            .entry(section)
            .or_insert_with(toml_edit::table)
            .as_table_like_mut()
            .ok_or_else(|| invalid(format!("{section} is not a section")))?
            .insert(key, toml_edit::value(new));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(Error::io(parent))?;
        }
        write_file(path, |file| {
            file.write_all(document.to_string().as_bytes())
                .map_err(Error::io(path))
        })
    }
}

/// If this folder is next to the program, everything is kept in it, so that the
/// program can be used and removed without an installation.
const PORTABLE_FOLDER: &str = "MinutiaeData";

/// Where the application keeps its files.
#[derive(Debug, Clone)]
pub struct AppPaths {
    home: PathBuf,
    data: PathBuf,
    config: PathBuf,
}

impl AppPaths {
    /// The folder `MinutiaeData` next to the program if it exists, or else the
    /// standard folders of the operating system.
    ///
    /// # Errors
    ///
    /// Fails if the user has no home folder.
    pub fn standard() -> Result<Self> {
        let user = BaseDirs::new().ok_or(Error::NoHomeFolder)?;
        let program = env::current_exe().map_err(Error::io("the program"))?;
        if let Some(paths) = Self::portable(&program, user.home_dir()) {
            return Ok(paths);
        }
        let folders = ProjectDirs::from("", "", "Minutiae").ok_or(Error::NoHomeFolder)?;
        Ok(Self {
            home: user.home_dir().to_owned(),
            // On Windows the other data folder may be copied to a server of
            // the company.
            data: folders.data_local_dir().to_owned(),
            config: folders.config_dir().to_owned(),
        })
    }

    fn portable(program: &Path, home: &Path) -> Option<Self> {
        let folder = program.parent()?.join(PORTABLE_FOLDER);
        folder.is_dir().then(|| Self {
            home: home.to_owned(),
            data: folder.clone(),
            config: folder,
        })
    }

    /// The settings file.
    #[must_use]
    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// The folder of all meetings: the one from the settings, or the default.
    ///
    /// # Errors
    ///
    /// Fails if the folder in the settings is not a full path. It would
    /// otherwise depend on where the program was started.
    pub fn meetings(&self, storage: &StorageConfig) -> Result<PathBuf> {
        let Some(folder) = &storage.folder else {
            return Ok(self.data.join("meetings"));
        };
        let folder = match folder.strip_prefix("~") {
            Ok(rest) => self.home.join(rest),
            Err(_) => folder.clone(),
        };
        if folder.is_absolute() {
            Ok(folder)
        } else {
            Err(Error::RelativeFolder(folder))
        }
    }

    /// The Whisper model used when the settings name none.
    #[must_use]
    pub fn default_model(&self) -> PathBuf {
        self.data.join("models").join("ggml-small.bin")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(text: &str) -> Result<Config> {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config.toml");
        fs::write(&path, text).unwrap();
        Config::load(&path)
    }

    #[test]
    fn a_folder_next_to_the_program_holds_everything() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("Minutiae.exe");
        assert!(AppPaths::portable(&program, Path::new("/home")).is_none());

        let data = folder.path().join(PORTABLE_FOLDER);
        fs::create_dir(&data).unwrap();
        let paths = AppPaths::portable(&program, Path::new("/home")).unwrap();
        assert_eq!(paths.config_file(), data.join("config.toml"));
        assert_eq!(paths.default_model(), data.join("models/ggml-small.bin"));
        let meetings = paths.meetings(&StorageConfig::default()).unwrap();
        assert_eq!(meetings, data.join("meetings"));
    }

    #[test]
    fn a_missing_file_means_defaults() {
        let config = Config::load(Path::new("no-such-config.toml")).unwrap();
        assert_eq!(config, Config::default());
    }

    #[test]
    fn settings_are_read() {
        let config = load(
            "[whisper]\nlanguage = \"el\"\n[llm]\nurl = \"http://localhost:1/v1\"\nmodel = \"gemma\"",
        )
        .unwrap();
        assert_eq!(config.whisper.language.as_deref(), Some("el"));
        assert_eq!(config.llm.unwrap().model, "gemma");
    }

    #[test]
    fn the_meetings_folder_can_be_chosen() {
        let home = env::temp_dir();
        let paths = AppPaths {
            home: home.clone(),
            data: home.join("data"),
            config: home.join("config"),
        };
        let meetings = |folder: Option<&Path>| {
            paths.meetings(&StorageConfig {
                folder: folder.map(Path::to_owned),
            })
        };
        let default = home.join("data").join("meetings");
        assert_eq!(meetings(None).unwrap(), default);
        let chosen = home.join("Συναντήσεις");
        assert_eq!(meetings(Some(&chosen)).unwrap(), chosen);
        assert_eq!(meetings(Some(Path::new("~/Συναντήσεις"))).unwrap(), chosen);
        for relative in ["meetings", "", "../x"] {
            assert!(matches!(
                meetings(Some(Path::new(relative))),
                Err(Error::RelativeFolder(_))
            ));
        }
    }

    #[test]
    fn an_update_keeps_the_key_and_the_comments() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new").join("config.toml");
        let chosen = folder.path().join("Meetings");
        let greek = "el".parse().unwrap();
        Config::set_language(&path, &greek).unwrap();
        assert_eq!(Config::load(&path).unwrap().storage.folder, None);
        fs::write(
            &path,
            "# mine\n[llm]\nurl = \"u\"\nmodel = \"m\"\napi_key = \"k\" # secret\n",
        )
        .unwrap();
        Config::set_folder(&path, &chosen).unwrap();
        Config::set_language(&path, &greek).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "others can read the key");
        }
        assert!(text.starts_with("# mine\n[llm]"), "{text}");
        assert!(text.contains("api_key = \"k\" # secret"), "{text}");
        let config = Config::load(&path).unwrap();
        assert_eq!(config.storage.folder, Some(chosen));
        assert_eq!(config.whisper.language.as_deref(), Some("el"));
    }

    #[test]
    fn a_mistake_is_reported_without_quoting_the_file() {
        let error = load("[llm]\nurl = \"x\"\nmodel = \"m\"\napi_kye = \"test-key\"")
            .unwrap_err()
            .to_string();
        assert!(error.contains("api_kye"), "{error}");
        assert!(!error.contains("test-key"), "{error}");
    }
}
