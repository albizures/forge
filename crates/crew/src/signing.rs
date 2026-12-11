//! Crew's signing key: PASERK `k4.secret`, in an owner-only file in the daemon's directory. The
//! daemon makes it on its first start and reads it on every later one. Only the daemon holds it.
use crate::{
    failure::{Failure, Word},
    paths::KEY,
    wire::identity::PublicKey,
};
use forge_identity::{Claims, SecretKey};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::SystemTime,
};

pub(crate) struct Signing {
    directory: PathBuf,
    key: Mutex<SecretKey>,
}

impl Signing {
    /// Reads the key in a directory whose lock the caller holds, making it if there is none. A key
    /// that cannot be read, or is no `k4.secret`, is refused and left as it is.
    pub(crate) fn open(directory: &Path) -> Result<Self, Failure> {
        let path = directory.join(KEY);
        let key = match fs::read_to_string(&path) {
            Ok(text) => text.trim_end().parse().map_err(|_| {
                unusable(&format!(
                    "{KEY} is not a PASERK k4.secret key. It was left as it is"
                ))
            })?,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let key = generate()?;
                write(directory, &key)?;
                tracing::info!(key_id = %key.public_key().key_id(), "made a signing key");
                key
            }
            Err(error) => return Err(unusable(&format!("{KEY} cannot be read ({error})"))),
        };
        Ok(Self {
            directory: directory.to_owned(),
            key: Mutex::new(key),
        })
    }

    /// The public half of the key that signs now.
    pub(crate) fn public_key(&self) -> PublicKey {
        shown(&self.key())
    }

    /// Signs an Identity Token naming the Principal and the Start it was made for, with no expiry.
    pub(crate) fn sign(&self, principal: &str, start: &str) -> Result<String, Failure> {
        let principal = principal.parse().map_err(|error| {
            Failure::new(Word::Unknown, format!("no token was signed ({error})."))
        })?;
        let claims = Claims {
            principal,
            start: Some(start.to_owned()),
            expires: None,
        };
        forge_identity::sign(&self.key(), &claims, SystemTime::now())
            .map_err(|error| Failure::new(Word::Unknown, format!("no token was signed ({error}).")))
    }

    /// What a token says, if the key that signs now signed it.
    pub(crate) fn check(&self, token: &str) -> Option<forge_identity::Checked> {
        let trusted = [self.key().public_key()];
        forge_identity::check(token, &trusted, SystemTime::now()).ok()
    }

    /// Replaces the key with a new one, at once, and returns the old and the new public keys. If
    /// the new key cannot be kept, the old one stays in use.
    pub(crate) fn rotate(&self) -> Result<(PublicKey, PublicKey), Failure> {
        let mut key = self.key();
        let new = generate()?;
        write(&self.directory, &new)?;
        let old = std::mem::replace(&mut *key, new);
        tracing::info!(
            old = %old.public_key().key_id(),
            new = %key.public_key().key_id(),
            "rotated the signing key"
        );
        Ok((shown(&old), shown(&key)))
    }

    fn key(&self) -> MutexGuard<'_, SecretKey> {
        // Every change to the key is a whole replacement, so a panic leaves a whole key.
        self.key.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn shown(key: &SecretKey) -> PublicKey {
    let public = key.public_key();
    PublicKey {
        key_id: public.key_id().to_string(),
        public_key: public.to_string(),
    }
}

fn generate() -> Result<SecretKey, Failure> {
    SecretKey::generate()
        .map_err(|error| Failure::new(Word::Unknown, format!("no signing key was made ({error}).")))
}

/// Writes the key beside its place, owner-only, and moves it there whole, so that an interrupted
/// write never leaves half a key.
fn write(directory: &Path, key: &SecretKey) -> Result<(), Failure> {
    let unfinished = directory.join(format!("{KEY}.new"));
    let written = (|| {
        match fs::remove_file(&unfinished) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&unfinished)?;
        writeln!(file, "{}", key.to_paserk())?;
        file.sync_all()?;
        fs::rename(&unfinished, directory.join(KEY))?;
        File::open(directory)?.sync_all()
    })();
    written.map_err(|error| {
        if let Err(error) = fs::remove_file(&unfinished)
            && error.kind() != ErrorKind::NotFound
        {
            tracing::warn!(%error, "an unfinished key could not be removed");
        }
        Failure::new(
            Word::StorageError,
            format!("the daemon could not keep a new signing key in {KEY} ({error})."),
        )
    })
}

fn unusable(why: &str) -> Failure {
    Failure::new(
        Word::KeyUnusable,
        format!(
            "{why}. Put the key back, or move {KEY} aside so that the daemon makes a new one; every Tool that trusted the old key must then trust the new one."
        ),
    )
}
