//! Keeps meetings on disk, one folder each.
//!
//! ```text
//! <root>/<meeting id>/meeting.json
//!                     microphone.wav
//!                     system.wav
//!                     video.mp4
//!                     transcript.json
//!                     summary.json
//!                     minutes.md
//! ```

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use jiff::Timestamp;
use serde::{Serialize, de::DeserializeOwned};
use tempfile::NamedTempFile;

use crate::{
    Error, Result,
    meeting::{Meeting, MeetingId, Summary, Track, Transcript},
};

const MEETING_FILE: &str = "meeting.json";
const VIDEO_FILE: &str = "video.mp4";
const TRANSCRIPT_FILE: &str = "transcript.json";
const SUMMARY_FILE: &str = "summary.json";
const MINUTES_FILE: &str = "minutes.md";

/// A folder of meetings.
#[derive(Debug, Clone)]
pub struct MeetingStore {
    root: PathBuf,
}

impl MeetingStore {
    /// Opens the store, creating its folder if needed.
    ///
    /// # Errors
    ///
    /// Fails if the folder cannot be created.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root).map_err(Error::io(&root))?;
        Ok(Self { root })
    }

    /// Creates a meeting that starts at `started_at`.
    ///
    /// # Errors
    ///
    /// Fails if the meeting cannot be written.
    pub fn create(&self, title: &str, started_at: Timestamp) -> Result<Meeting> {
        let mut attempt = 1;
        let id = loop {
            let id = MeetingId::from_start(started_at, attempt);
            let folder = self.folder(&id);
            match create_private_dir(&folder) {
                Ok(()) => break id,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
                Err(error) => return Err(Error::io(folder)(error)),
            }
        };
        let meeting = Meeting {
            id,
            title: title.to_owned(),
            started_at,
            duration_ms: None,
        };
        self.save(&meeting)?;
        Ok(meeting)
    }

    /// Writes the meeting's details.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be written.
    pub fn save(&self, meeting: &Meeting) -> Result<()> {
        write_json(&self.folder(&meeting.id).join(MEETING_FILE), meeting)
    }

    /// Reads a meeting's details.
    ///
    /// # Errors
    ///
    /// Fails if there is no such meeting or its file is damaged.
    pub fn load(&self, id: &MeetingId) -> Result<Meeting> {
        read_json(&self.folder(id).join(MEETING_FILE))?
            .ok_or_else(|| Error::MeetingNotFound(id.to_string()))
    }

    /// Deletes a meeting with its audio, transcript and summary. It cannot be
    /// undone.
    ///
    /// # Errors
    ///
    /// Fails if there is no such meeting or it cannot be deleted.
    pub fn delete(&self, id: &MeetingId) -> Result<()> {
        let folder = self.folder(id);
        fs::remove_dir_all(&folder).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Error::MeetingNotFound(id.to_string()),
            _ => Error::io(folder)(error),
        })
    }

    /// Lists all meetings, newest first. Folders that are not meetings are
    /// ignored.
    ///
    /// # Errors
    ///
    /// Fails if the store or one of its meetings cannot be read.
    pub fn list(&self) -> Result<Vec<Meeting>> {
        let mut meetings: Vec<Meeting> = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(Error::io(&self.root))? {
            let entry = entry.map_err(Error::io(&self.root))?;
            let Some(id) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<MeetingId>().ok())
            else {
                continue;
            };
            if let Some(meeting) = read_json(&self.folder(&id).join(MEETING_FILE))? {
                meetings.push(meeting);
            }
        }
        meetings.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
        Ok(meetings)
    }

    /// Where a track of the meeting is stored. The file may not exist.
    #[must_use]
    pub fn track_path(&self, id: &MeetingId, track: Track) -> PathBuf {
        self.folder(id).join(track.file_name())
    }

    /// Where the movie of the meeting is stored. The file may not exist.
    #[must_use]
    pub fn video_path(&self, id: &MeetingId) -> PathBuf {
        self.folder(id).join(VIDEO_FILE)
    }

    /// Writes the transcript.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be written.
    pub fn save_transcript(&self, id: &MeetingId, transcript: &Transcript) -> Result<()> {
        write_json(&self.folder(id).join(TRANSCRIPT_FILE), transcript)
    }

    /// Reads the transcript, if there is one.
    ///
    /// # Errors
    ///
    /// Fails if the file is damaged.
    pub fn load_transcript(&self, id: &MeetingId) -> Result<Option<Transcript>> {
        read_json(&self.folder(id).join(TRANSCRIPT_FILE))
    }

    /// Writes the summary.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be written.
    pub fn save_summary(&self, id: &MeetingId, summary: &Summary) -> Result<()> {
        write_json(&self.folder(id).join(SUMMARY_FILE), summary)
    }

    /// Reads the summary, if there is one.
    ///
    /// # Errors
    ///
    /// Fails if the file is damaged.
    pub fn load_summary(&self, id: &MeetingId) -> Result<Option<Summary>> {
        read_json(&self.folder(id).join(SUMMARY_FILE))
    }

    /// Where the minutes are stored. The file may not exist.
    #[must_use]
    pub fn minutes_path(&self, id: &MeetingId) -> PathBuf {
        self.folder(id).join(MINUTES_FILE)
    }

    /// Writes the minutes. Existing ones may hold the user's own edits, so
    /// they are kept as `minutes-1.md`, `minutes-2.md` and so on.
    ///
    /// # Errors
    ///
    /// Fails if a file cannot be written.
    pub fn save_minutes(&self, id: &MeetingId, markdown: &str) -> Result<()> {
        let path = self.minutes_path(id);
        match fs::read(&path) {
            Ok(existing) if existing == markdown.as_bytes() => return Ok(()),
            Ok(_) => {
                let backup = (1_u32..)
                    .map(|n| self.folder(id).join(format!("minutes-{n}.md")))
                    .find(|backup| !backup.exists())
                    .unwrap_or_else(|| path.with_extension("old.md"));
                fs::rename(&path, &backup).map_err(Error::io(backup))?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(Error::io(path)(error)),
        }
        write_file(&path, |file| {
            file.write_all(markdown.as_bytes())
                .map_err(Error::io(&path))
        })
    }

    /// The folder with all files of a meeting. It may not exist.
    #[must_use]
    pub fn folder(&self, id: &MeetingId) -> PathBuf {
        self.root.join(id.as_str())
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_file(path, |file| {
        serde_json::to_writer_pretty(file, value).map_err(|source| Error::Json {
            path: path.to_owned(),
            source,
        })
    })
}

/// Creates a folder that other users of the computer cannot open.
#[cfg(unix)]
fn create_private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    fs::DirBuilder::new().mode(0o700).create(path)
}

/// Creates a folder. On Windows it inherits who may open it from its parent.
#[cfg(not(unix))]
fn create_private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

/// Writes through a temporary file, so a crash never leaves half a file.
pub(crate) fn write_file(
    path: &Path,
    write: impl FnOnce(&mut NamedTempFile) -> Result<()>,
) -> Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut file = NamedTempFile::new_in(folder).map_err(Error::io(folder))?;
    write(&mut file)?;
    file.as_file().sync_all().map_err(Error::io(path))?;
    file.persist(path)
        .map_err(|error| Error::io(path)(error.error))?;
    Ok(())
}

/// Reads a JSON file; `None` if it does not exist.
fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::io(path)(error)),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|source| Error::Json {
            path: path.to_owned(),
            source,
        })
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn store() -> (TempDir, MeetingStore) {
        let folder = tempfile::tempdir().unwrap();
        let store = MeetingStore::open(folder.path().join("meetings")).unwrap();
        (folder, store)
    }

    fn time(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn other_users_cannot_open_a_meeting() {
        use std::os::unix::fs::PermissionsExt;

        let folder = tempfile::tempdir().unwrap();
        let store = MeetingStore::open(folder.path()).unwrap();
        let meeting = store.create("private", Timestamp::UNIX_EPOCH).unwrap();
        let mode = fs::metadata(store.folder(&meeting.id))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }

    #[test]
    fn a_created_meeting_can_be_loaded() {
        let (_folder, store) = store();
        let meeting = store
            .create("Συνάντηση", time("2027-01-01T09:30:00Z"))
            .unwrap();
        assert_eq!(store.load(&meeting.id).unwrap(), meeting);
    }

    #[test]
    fn meetings_of_the_same_second_get_different_ids() {
        let (_folder, store) = store();
        let start = time("2027-01-01T09:30:00Z");
        let first = store.create("a", start).unwrap();
        let second = store.create("b", start).unwrap();
        assert_ne!(first.id, second.id);
    }

    #[test]
    fn list_is_newest_first_and_ignores_other_folders() {
        let (_folder, store) = store();
        store.create("old", time("2026-01-01T00:00:00Z")).unwrap();
        store.create("new", time("2027-01-01T00:00:00Z")).unwrap();
        fs::create_dir(store.root.join("notes")).unwrap();
        fs::create_dir(store.root.join("123")).unwrap();
        let titles: Vec<_> = store.list().unwrap().into_iter().map(|m| m.title).collect();
        assert_eq!(titles, ["new", "old"]);
    }

    #[test]
    fn a_deleted_meeting_is_gone_and_others_stay() {
        let (_folder, store) = store();
        let start = time("2027-01-01T09:30:00Z");
        let first = store.create("a", start).unwrap();
        let second = store.create("b", start).unwrap();
        store.delete(&first.id).unwrap();
        assert_eq!(store.list().unwrap(), [second]);
        assert!(matches!(
            store.delete(&first.id),
            Err(Error::MeetingNotFound(_))
        ));
    }

    #[test]
    fn a_missing_meeting_is_reported() {
        let (_folder, store) = store();
        let id = "20270101-000000".parse().unwrap();
        assert!(matches!(store.load(&id), Err(Error::MeetingNotFound(_))));
        assert_eq!(store.load_transcript(&id).unwrap(), None);
    }

    #[test]
    fn edited_minutes_are_never_lost() {
        let (_folder, store) = store();
        let id = store.create("a", time("2027-01-01T00:00:00Z")).unwrap().id;
        let read = |name: &str| fs::read_to_string(store.folder(&id).join(name)).unwrap();

        store.save_minutes(&id, "first").unwrap();
        store.save_minutes(&id, "first").unwrap();
        assert!(!store.folder(&id).join("minutes-1.md").exists());

        fs::write(store.minutes_path(&id), "edited").unwrap();
        store.save_minutes(&id, "second").unwrap();
        store.save_minutes(&id, "third").unwrap();
        assert_eq!(read("minutes-1.md"), "edited");
        assert_eq!(read("minutes-2.md"), "second");
        assert_eq!(read("minutes.md"), "third");
    }

    #[test]
    fn a_damaged_file_is_an_error() {
        let (_folder, store) = store();
        let meeting = store.create("a", time("2027-01-01T00:00:00Z")).unwrap();
        fs::write(store.folder(&meeting.id).join(SUMMARY_FILE), "{").unwrap();
        assert!(matches!(
            store.load_summary(&meeting.id),
            Err(Error::Json { .. })
        ));
    }
}
