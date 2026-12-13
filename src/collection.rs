//! Explicit saves of a project-local collection. Never persist responses.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

use crate::request::Request;

pub(crate) struct Collection {
    path: PathBuf,
    original: Option<Vec<u8>>,
    pub(crate) requests: Vec<Request>,
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

impl Collection {
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        let original = read(&path)?;
        let mut requests: Vec<Request> = match &original {
            Some(bytes) => serde_json::from_slice(bytes)?,
            None => Vec::new(),
        };
        if requests.is_empty() {
            requests.push(Request::default());
        }
        Ok(Self {
            path,
            original,
            requests,
        })
    }

    pub(crate) fn save(&mut self) -> io::Result<()> {
        use std::io::Write;

        // Detect intervening edits before replacing a file shared by multiple sessions.
        if read(&self.path)? != self.original {
            return Err(io::Error::other(
                "Collection changed on disk. Reopen before saving.",
            ));
        }
        let mut bytes = serde_json::to_vec_pretty(&self.requests)?;
        bytes.push(b'\n');
        let directory = self.path.parent().unwrap_or(Path::new("."));
        let mut file = NamedTempFile::new_in(directory)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        self.original = Some(bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_only_on_demand_and_preserves_external_changes() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("collection.json");
        let mut collection = Collection::open(path.clone())?;
        collection.requests[0].body = "one\ntwo 🦀".into();
        assert!(
            !path.exists(),
            "opening a draft should leave the disk untouched"
        );
        collection.save()?;
        assert_eq!(
            Collection::open(path.clone())?.requests,
            collection.requests
        );
        fs::write(&path, "invalid JSON")?;
        assert!(collection.save().is_err());
        assert!(Collection::open(path.clone()).is_err());
        assert_eq!(fs::read_to_string(path)?, "invalid JSON");
        Ok(())
    }
}
