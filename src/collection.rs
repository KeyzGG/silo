//! Explicit saves of a project-local collection. Never persist responses.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

use crate::credentials::{self, Native, Secrets};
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
        self.save_with(&Native)
    }

    fn save_with(&mut self, store: &impl Secrets) -> io::Result<()> {
        use std::io::Write;

        // Detect intervening edits before replacing a file shared by multiple sessions.
        if read(&self.path)? != self.original {
            return Err(io::Error::other(
                "Collection changed on disk. Reopen before saving.",
            ));
        }
        for (index, request) in self.requests.iter_mut().enumerate() {
            credentials::protect(store, request)
                .map_err(|error| io::Error::other(format!("#{} {error}", index + 1)))?;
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

    #[test]
    fn migrates_legacy_headers_without_writing_the_secret_again() -> io::Result<()> {
        use crate::credentials::tests::Memory;

        let directory = tempfile::tempdir()?;
        let path = directory.path().join("collection.json");
        let legacy = Request {
            headers: "X-Example: abc\nAuThorization: Bearer sensitive-data\nCookie: session=abc"
                .into(),
            url: "https://example.org/".into(),
            ..Request::default()
        };
        fs::write(&path, serde_json::to_vec(&[legacy])?)?;
        let mut collection = Collection::open(path.clone())?;
        collection.save_with(&Memory::default())?;
        let saved = fs::read_to_string(&path)?;
        assert!(!saved.contains("sensitive-data"));
        assert!(!saved.contains("session=abc"));
        assert!(saved.contains("X-Example: abc"));
        assert_eq!(saved.matches("{{silo:").count(), 2);
        collection.save()?;
        assert_eq!(fs::read_to_string(path)?, saved);
        Ok(())
    }

    #[test]
    fn locked_keyring_does_not_fall_back_to_plaintext() -> io::Result<()> {
        use crate::credentials::CredentialError;
        use secrecy::SecretString;

        struct Locked;

        impl Secrets for Locked {
            fn put(&self, _: &str, _: &str) -> Result<(), CredentialError> {
                Err(CredentialError::Unavailable)
            }

            fn get(&self, _: &str) -> Result<SecretString, CredentialError> {
                Err(CredentialError::Unavailable)
            }
        }

        let directory = tempfile::tempdir()?;
        let path = directory.path().join("collection.json");
        let mut collection = Collection::open(path.clone())?;
        collection.requests[0].url = "https://example.org/".into();
        collection.requests[0].headers = "X-API-Key: sensitive-data".into();
        let error = collection
            .save_with(&Locked)
            .expect_err("keyring should fail");
        assert!(!error.to_string().contains("sensitive-data"));
        assert!(!path.exists());
        Ok(())
    }
}
