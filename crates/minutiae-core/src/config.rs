//! Settings and folders of the application.
//!
//! ```toml
//! [whisper]
//! model = "/path/to/ggml-small.bin" # default: models/ggml-small.bin in the data folder
//! language = "el"                   # default: "auto"
//!
//! [llm]
//! url = "http://localhost:11434/v1"
//! model = "gemma3:4b"
//! ```

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use directories::ProjectDirs;
use serde::Deserialize;

use crate::{
    Error, Result,
    llm::{LlmConfig, Secret},
};

/// Overrides `llm.api_key`.
pub const API_KEY_VARIABLE: &str = "MINUTIAE_LLM_API_KEY";

/// The contents of `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Transcription.
    pub whisper: WhisperConfig,
    /// Summaries. Without it, meetings can only be transcribed.
    pub llm: Option<LlmConfig>,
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
}

/// Where the application keeps its files.
#[derive(Debug, Clone)]
pub struct AppPaths {
    data: PathBuf,
    config: PathBuf,
}

impl AppPaths {
    /// The standard folders of the operating system.
    ///
    /// # Errors
    ///
    /// Fails if the user has no home folder.
    pub fn standard() -> Result<Self> {
        let folders = ProjectDirs::from("", "", "Minutiae").ok_or(Error::NoHomeFolder)?;
        Ok(Self {
            data: folders.data_dir().to_owned(),
            config: folders.config_dir().to_owned(),
        })
    }

    /// The settings file.
    #[must_use]
    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// The folder of all meetings.
    #[must_use]
    pub fn meetings(&self) -> PathBuf {
        self.data.join("meetings")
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
    fn a_mistake_is_reported_without_quoting_the_file() {
        let error = load("[llm]\nurl = \"x\"\nmodel = \"m\"\napi_kye = \"test-key\"")
            .unwrap_err()
            .to_string();
        assert!(error.contains("api_kye"), "{error}");
        assert!(!error.contains("test-key"), "{error}");
    }
}
