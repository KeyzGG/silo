//! Store complete header values in the local OS keyring. Collection files are
//! untrusted. A reference alone must never authorize a different destination.

use std::sync::Arc;

#[cfg(target_os = "macos")]
use apple_native_keyring_store::keychain::Store;
#[cfg(target_os = "linux")]
use dbus_secret_service_keyring_store::Store;
use keyring_core::{CredentialStore, Entry};
use reqwest::Url;
use reqwest::header::{CONTENT_LENGTH, HOST, HeaderName, HeaderValue, TRANSFER_ENCODING};
use secrecy::{ExposeSecret, SecretString};
use thiserror::Error;
#[cfg(target_os = "windows")]
use windows_native_keyring_store::Store;

use crate::request::Request;

const SERVICE: &str = "io.github.keyzgg.silo";
const PREFIX: &str = "{{silo:";

/// Keep platform errors out of the UI. Some variants contain the secret bytes.
#[derive(Debug, Error)]
pub(crate) enum CredentialError {
    #[error("Unlock the OS credential store and try again")]
    Unavailable,
    #[error("No credential for this origin and header. Press a to replace")]
    Missing,
    #[error("Invalid credential reference. Press a to replace")]
    Reference,
    #[error("Enter an HTTP(S) URL without embedded credentials")]
    Url,
    #[error("Use a header instead of a credential in the URL")]
    Query,
    #[error("Enter one valid header as Name: value")]
    Header,
    #[error("Credential exceeds the platform size limit")]
    TooLong,
}

impl From<keyring_core::Error> for CredentialError {
    fn from(error: keyring_core::Error) -> Self {
        match error {
            keyring_core::Error::NoEntry => Self::Missing,
            keyring_core::Error::TooLong(..) => Self::TooLong,
            _ => Self::Unavailable,
        }
    }
}

pub(crate) trait Secrets {
    fn put(&self, account: &str, value: &str) -> Result<(), CredentialError>;
    fn get(&self, account: &str) -> Result<SecretString, CredentialError>;
}

pub(crate) struct Native;

impl Native {
    fn entry(account: &str) -> Result<Entry, CredentialError> {
        // Connect lazily so public requests work without a desktop session.
        let store: Arc<CredentialStore> = Store::new()?;
        #[cfg(target_os = "windows")]
        {
            use std::collections::HashMap;

            // Windows defaults to enterprise roaming.
            let options = HashMap::from([("persistence", "local")]);
            Ok(Entry::new_in_store_with_modifiers(
                &store, SERVICE, account, &options,
            )?)
        }
        #[cfg(not(target_os = "windows"))]
        Ok(Entry::new_in_store(&store, SERVICE, account)?)
    }
}

impl Secrets for Native {
    fn put(&self, account: &str, value: &str) -> Result<(), CredentialError> {
        Ok(Self::entry(account)?.set_password(value)?)
    }

    fn get(&self, account: &str) -> Result<SecretString, CredentialError> {
        Ok(Self::entry(account)?.get_password()?.into())
    }
}

pub(crate) fn sensitive(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "api-key"
            | "apikey"
            | "x-api-key"
            | "x-auth-token"
            | "x-access-token"
            | "private-token"
    )
}

pub(crate) fn check_url(url: &Url) -> Result<(), CredentialError> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(CredentialError::Url);
    }
    if url.query_pairs().any(|(key, _)| {
        matches!(
            key.to_ascii_lowercase().as_str(),
            "api_key"
                | "apikey"
                | "api-key"
                | "access_token"
                | "token"
                | "password"
                | "client_secret"
        )
    }) {
        return Err(CredentialError::Query);
    }
    Ok(())
}

fn account(url: &Url, name: &HeaderName, id: &str) -> String {
    format!("{} {name} {id}", url.origin().ascii_serialization())
}

fn reference(value: &str) -> Result<Option<&str>, CredentialError> {
    if !value.contains(PREFIX) {
        return Ok(None);
    }
    let id = value
        .strip_prefix(PREFIX)
        .and_then(|s| s.strip_suffix("}}"))
        .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(CredentialError::Reference)?;
    Ok(Some(id))
}

fn store_value(
    store: &impl Secrets,
    url: &Url,
    name: &HeaderName,
    value: &str,
) -> Result<String, CredentialError> {
    if value.is_empty()
        || value.contains(PREFIX)
        || HeaderValue::from_str(value).is_err()
        || matches!(*name, HOST | CONTENT_LENGTH | TRANSFER_ENCODING)
    {
        return Err(CredentialError::Header);
    }
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| CredentialError::Unavailable)?;
    let id = format!("{:032x}", u128::from_be_bytes(bytes));
    store.put(&account(url, name, &id), value)?;
    Ok(format!("{PREFIX}{id}}}}}"))
}

/// Store a masked input and replace any previous header of the same name.
pub(crate) fn insert(
    store: &impl Secrets,
    request: &mut Request,
    input: &str,
) -> Result<(), CredentialError> {
    let url = Url::parse(request.url.trim()).map_err(|_| CredentialError::Url)?;
    check_url(&url)?;
    let (name, value) = input.split_once(':').ok_or(CredentialError::Header)?;
    let name =
        HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| CredentialError::Header)?;
    let marker = store_value(store, &url, &name, value.trim())?;
    let mut lines: Vec<_> = request
        .headers
        .lines()
        .filter(|line| {
            !line
                .split_once(':')
                .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case(name.as_str()))
        })
        .collect();
    let header = format!("{name}: {marker}");
    lines.push(&header);
    request.headers = lines.join("\n");
    Ok(())
}

/// Protect conventional plaintext headers, including collections from earlier builds.
/// The old file stays untouched if any write to the keyring fails.
pub(crate) fn protect(store: &impl Secrets, request: &mut Request) -> Result<(), CredentialError> {
    let url = Url::parse(request.url.trim()).ok();
    if let Some(url) = &url {
        check_url(url)?;
    } else if request.url.contains('@') || request.url.contains('?') {
        return Err(CredentialError::Url);
    }
    let mut protected = String::new();
    for line in request.headers.split_inclusive('\n') {
        if line.trim().is_empty() {
            protected.push_str(line);
            continue;
        }
        let (name, value) = line.split_once(':').ok_or(CredentialError::Header)?;
        let name =
            HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| CredentialError::Header)?;
        let value = value.trim();
        if reference(value)?.is_none() && sensitive(name.as_str()) && !value.is_empty() {
            let url = url.as_ref().ok_or(CredentialError::Url)?;
            let marker = store_value(store, url, &name, value)?;
            protected.push_str(&format!("{name}: {marker}"));
            if line.ends_with('\n') {
                protected.push('\n');
            }
        } else {
            protected.push_str(line);
        }
    }
    request.headers = protected;
    Ok(())
}

pub(crate) fn resolve(
    store: &impl Secrets,
    url: &Url,
    name: &HeaderName,
    value: &str,
) -> Result<HeaderValue, CredentialError> {
    let mut header = if let Some(id) = reference(value)? {
        let secret = store.get(&account(url, name, id))?;
        HeaderValue::from_str(secret.expose_secret()).map_err(|_| CredentialError::Header)?
    } else {
        let mut header = HeaderValue::from_str(value).map_err(|_| CredentialError::Header)?;
        header.set_sensitive(sensitive(name.as_str()));
        return Ok(header);
    };
    header.set_sensitive(true);
    Ok(header)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::error::Error;

    use super::*;

    #[derive(Default)]
    pub(crate) struct Memory(RefCell<HashMap<String, SecretString>>);

    impl Secrets for Memory {
        fn put(&self, account: &str, value: &str) -> Result<(), CredentialError> {
            self.0.borrow_mut().insert(account.into(), value.into());
            Ok(())
        }

        fn get(&self, account: &str) -> Result<SecretString, CredentialError> {
            self.0
                .borrow()
                .get(account)
                .cloned()
                .ok_or(CredentialError::Missing)
        }
    }

    #[test]
    fn validates_urls_before_using_credentials() -> Result<(), Box<dyn Error>> {
        for url in [
            "https://name:pass@example.org",
            "https://example.org?%74oken=test",
        ] {
            assert!(check_url(&Url::parse(url)?).is_err());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an unlocked OS credential store"]
    fn native_round_trip() -> Result<(), Box<dyn Error>> {
        let mut request = Request {
            url: "https://example.invalid".into(),
            ..Request::default()
        };
        insert(&Native, &mut request, "X-Test: native-test-value")?;
        let url = Url::parse(&request.url)?;
        let name = HeaderName::from_static("x-test");
        let (_, marker) = request.headers.split_once(": ").expect("generated header");
        let id = reference(marker)?.expect("generated credential ID");
        let entry = Native::entry(&account(&url, &name, id))?;
        let result = resolve(&Native, &url, &name, marker);
        entry.delete_credential()?;
        assert_eq!(result?, "native-test-value");
        assert!(matches!(
            resolve(&Native, &url, &name, marker),
            Err(CredentialError::Missing)
        ));
        Ok(())
    }
}
