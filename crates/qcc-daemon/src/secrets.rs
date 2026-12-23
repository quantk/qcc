//! Where secret values live: the system keyring, or a file only the user can read
//! when there is no keyring.
//!
//! The core never touches a store itself. Every read and write runs on one worker
//! thread, in the order asked: a keyring may block (an unlock prompt, a slow
//! D-Bus), and the core must not. Names, scopes and times are kept apart from the
//! values, in `index.json`, so listing secrets never needs the keyring.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use qcc_domain::{SecretBackend, SecretBackendKind, SecretInfo};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

/// Which store the daemon keeps values in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SecretsBackend {
    /// The system keyring if it answers, else the file.
    #[default]
    Auto,
    /// The file, even if there is a keyring: for tests and for machines whose
    /// keyring the user does not want qcc in.
    File,
}

/// A place values are kept, by key (`global/NAME`, `project/<id>/NAME`).
pub(crate) trait SecretStore: Send {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    /// Deleting what is not there is not an error.
    fn delete(&self, key: &str) -> Result<(), String>;
}

pub(crate) type Job = Box<dyn FnOnce(&dyn SecretStore) + Send>;

/// Values in one JSON object, in a file of mode 0600 in a directory of mode 0700.
pub(crate) struct FileStore {
    path: PathBuf,
}

impl FileStore {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn read(&self) -> Result<BTreeMap<String, String>, String> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("{} is not valid: {error}", self.path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(error) => Err(format!("cannot read {}: {error}", self.path.display())),
        }
    }

    fn write(&self, values: &BTreeMap<String, String>) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(values).expect("strings serialize");
        write_private(&self.path, &bytes)
            .map_err(|error| format!("cannot write {}: {error}", self.path.display()))
    }

    fn exists(&self) -> bool {
        self.path.exists()
    }

    fn remove(&self) -> std::io::Result<()> {
        std::fs::remove_file(&self.path)
    }
}

impl SecretStore for FileStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.read()?.remove(key))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let mut values = self.read()?;
        values.insert(key.to_owned(), value.to_owned());
        self.write(&values)
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let mut values = self.read()?;
        if values.remove(key).is_some() {
            self.write(&values)?;
        }
        Ok(())
    }
}

/// Write a file only the user can read: next to it first, then renamed over it, so
/// a crash never leaves half a file. The directory is made private too.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let partial = path.with_extension("partial");
    // A partial file left by a crash may have any mode; `mode` applies only to a
    // file being created.
    match std::fs::remove_file(&partial) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file =
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&partial, path)
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod keyring_store {
    use super::SecretStore;

    /// The system keyring. Entries are named by the daemon's data directory, so
    /// two daemons with their own data (a dev build and the app) keep their own.
    pub(crate) struct KeyringStore {
        service: String,
    }

    impl KeyringStore {
        /// The keyring if it answers. Asking for an entry that is not there tells
        /// without asking the user to unlock anything.
        pub(crate) fn probe(service: String) -> Result<Self, String> {
            let store = Self { service };
            store.get("qcc-probe").map(|_| store)
        }

        fn entry(&self, key: &str) -> Result<keyring::Entry, String> {
            keyring::Entry::new(&self.service, key).map_err(|error| error.to_string())
        }
    }

    impl SecretStore for KeyringStore {
        fn get(&self, key: &str) -> Result<Option<String>, String> {
            match self.entry(key)?.get_password() {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(error.to_string()),
            }
        }

        fn set(&self, key: &str, value: &str) -> Result<(), String> {
            self.entry(key)?.set_password(value).map_err(|error| error.to_string())
        }

        fn delete(&self, key: &str) -> Result<(), String> {
            match self.entry(key)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(error) => Err(error.to_string()),
            }
        }
    }

    pub(crate) fn name() -> &'static str {
        if cfg!(target_os = "macos") {
            "the macOS Keychain"
        } else if cfg!(windows) {
            "the Windows Credential Manager"
        } else {
            "Secret Service"
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod keyring_store {
    pub(crate) struct KeyringStore;

    impl KeyringStore {
        pub(crate) fn probe(_service: String) -> Result<Self, String> {
            Err("qcc has no keyring support on this system".into())
        }
    }

    impl super::SecretStore for KeyringStore {
        fn get(&self, _key: &str) -> Result<Option<String>, String> {
            unreachable!("never probed successfully")
        }
        fn set(&self, _key: &str, _value: &str) -> Result<(), String> {
            unreachable!("never probed successfully")
        }
        fn delete(&self, _key: &str) -> Result<(), String> {
            unreachable!("never probed successfully")
        }
    }

    pub(crate) fn name() -> &'static str {
        "keyring"
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    secrets: Vec<SecretInfo>,
}

/// The names and times of the secrets, and the worker that holds their values.
pub(crate) struct Vault {
    pub(crate) backend: SecretBackend,
    index_path: PathBuf,
    /// By scope, then name.
    pub(crate) secrets: Vec<SecretInfo>,
    worker: mpsc::Sender<Job>,
}

/// Submits jobs to the secrets worker, in order with the core's own.
#[derive(Clone)]
pub(crate) struct Submitter(mpsc::Sender<Job>);

impl Submitter {
    pub(crate) fn submit(&self, job: Job) {
        if self.0.send(job).is_err() {
            tracing::error!("the secrets worker is gone");
        }
    }

    /// Resolves once every job submitted before this call has run. Nothing joins
    /// the worker, so what is still queued when the process exits is lost.
    pub(crate) fn settled(&self) -> oneshot::Receiver<()> {
        let (done, settled) = oneshot::channel();
        self.submit(Box::new(move |_| {
            let _ = done.send(());
        }));
        settled
    }
}

/// Values that sat in the file while the keyring was away, to move into it.
pub(crate) struct Migration(FileStore);

impl Migration {
    /// Move every value into `store` and delete the file once all are there. A
    /// value that does not go leaves the file in place for the next start.
    pub(crate) fn run(self, store: &dyn SecretStore) -> Result<usize, String> {
        let values = self.0.read()?;
        for (key, value) in &values {
            store.set(key, value)?;
        }
        self.0
            .remove()
            .map_err(|error| format!("cannot remove {}: {error}", self.0.path.display()))?;
        Ok(values.len())
    }
}

impl Vault {
    /// Pick the store, start its worker and read the index. Returns the values to
    /// move from the file into the keyring, if there are any: the worker's first job.
    pub(crate) fn open(
        dir: &Path,
        choice: SecretsBackend,
        service: String,
    ) -> (Self, Option<Migration>) {
        let file = FileStore::new(dir.join("values.json"));
        let file_detail = |why: &str| format!("{why}; values are in {}", file.path.display());
        let (store, backend, migration): (Box<dyn SecretStore>, SecretBackend, _) = match choice {
            SecretsBackend::File => {
                let detail = file_detail("the file was chosen instead of the system keyring");
                let backend = SecretBackend { kind: SecretBackendKind::File, detail };
                (Box::new(FileStore::new(file.path.clone())), backend, None)
            }
            SecretsBackend::Auto => match keyring_store::KeyringStore::probe(service) {
                Ok(keyring) => {
                    let backend = SecretBackend {
                        kind: SecretBackendKind::Keyring,
                        detail: keyring_store::name().to_owned(),
                    };
                    let migration =
                        file.exists().then(|| Migration(FileStore::new(file.path.clone())));
                    (Box::new(keyring), backend, migration)
                }
                Err(error) => {
                    tracing::warn!(%error, "no system keyring; keeping secrets in a file");
                    let why = format!("{} is not available ({error})", keyring_store::name());
                    let backend =
                        SecretBackend { kind: SecretBackendKind::File, detail: file_detail(&why) };
                    (Box::new(FileStore::new(file.path.clone())), backend, None)
                }
            },
        };
        let (worker, jobs) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("qcc-secrets".into())
            .spawn(move || {
                for job in jobs {
                    job(store.as_ref());
                }
            })
            .expect("a thread starts");
        let index_path = dir.join("index.json");
        let secrets = read_index(&index_path);
        (Self { backend, index_path, secrets, worker }, migration)
    }

    /// Run `job` on the worker, after every job submitted before it.
    pub(crate) fn submit(&self, job: Job) {
        self.submitter().submit(job);
    }

    /// A handle that submits jobs from outside the core.
    pub(crate) fn submitter(&self) -> Submitter {
        Submitter(self.worker.clone())
    }

    pub(crate) fn find(&self, scope: &qcc_domain::SecretScope, name: &str) -> Option<&SecretInfo> {
        self.secrets.iter().find(|secret| &secret.scope == scope && secret.name == name)
    }

    /// Record that a value was set now.
    pub(crate) fn stored(
        &mut self,
        scope: qcc_domain::SecretScope,
        name: String,
        now: u64,
    ) -> SecretInfo {
        let info = match self.secrets.iter_mut().find(|s| s.scope == scope && s.name == name) {
            Some(known) => {
                known.updated_at = now;
                known.clone()
            }
            None => {
                let info = SecretInfo { name, scope, created_at: now, updated_at: now };
                self.secrets.push(info.clone());
                self.secrets.sort_by(|a, b| (&a.scope, &a.name).cmp(&(&b.scope, &b.name)));
                info
            }
        };
        self.save();
        info
    }

    pub(crate) fn forget(&mut self, scope: &qcc_domain::SecretScope, name: &str) {
        self.secrets.retain(|secret| !(&secret.scope == scope && secret.name == name));
        self.save();
    }

    fn save(&self) {
        let index = Index { secrets: self.secrets.clone() };
        let bytes = serde_json::to_vec_pretty(&index).expect("the index serializes");
        if let Err(error) = write_private(&self.index_path, &bytes) {
            tracing::error!(path = %self.index_path.display(), %error, "cannot write the secrets index");
        }
    }
}

fn read_index(path: &Path) -> Vec<SecretInfo> {
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<Index>(&bytes) {
            Ok(index) => index.secrets,
            Err(error) => {
                tracing::error!(path = %path.display(), %error, "the secrets index is not valid");
                Vec::new()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            tracing::error!(path = %path.display(), %error, "cannot read the secrets index");
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn the_file_store_keeps_values_where_only_the_user_reads_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets/values.json");
        let store = FileStore::new(path.clone());
        assert_eq!(store.get("global/A").unwrap(), None);
        store.set("global/A", "one").unwrap();
        store.set("project/p1/A", "two").unwrap();
        store.set("global/A", "three").unwrap();
        assert_eq!(store.get("global/A").unwrap().as_deref(), Some("three"));
        assert_eq!(store.get("project/p1/A").unwrap().as_deref(), Some("two"));
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        store.delete("global/A").unwrap();
        store.delete("global/never").unwrap();
        assert_eq!(store.get("global/A").unwrap(), None);
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn a_stale_partial_file_does_not_lend_its_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("values.json");
        let partial = path.with_extension("partial");
        std::fs::write(&partial, "old").unwrap();
        std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, b"{}").unwrap();
        assert_eq!(mode(&path), 0o600);
        assert!(!partial.exists());
    }

    #[test]
    fn migration_moves_every_value_and_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let from = FileStore::new(dir.path().join("values.json"));
        from.set("global/A", "a-value").unwrap();
        from.set("global/B", "b-value").unwrap();
        let to = FileStore::new(dir.path().join("other.json"));
        let moved = Migration(FileStore::new(dir.path().join("values.json"))).run(&to).unwrap();
        assert_eq!(moved, 2);
        assert!(!from.exists());
        assert_eq!(to.get("global/B").unwrap().as_deref(), Some("b-value"));
    }

    #[test]
    fn the_index_survives_a_restart_and_keeps_its_order() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Vault::open(dir.path(), SecretsBackend::File, "test".into()).0;
        let mut vault = open();
        assert_eq!(vault.backend.kind, SecretBackendKind::File);
        let project = qcc_domain::SecretScope::Project { project: "p1".into() };
        vault.stored(project.clone(), "B".into(), 1);
        vault.stored(qcc_domain::SecretScope::Global, "Z".into(), 2);
        vault.stored(qcc_domain::SecretScope::Global, "A".into(), 3);
        vault.stored(project.clone(), "B".into(), 4);
        let vault = open();
        let names: Vec<(&str, u64, u64)> =
            vault.secrets.iter().map(|s| (s.name.as_str(), s.created_at, s.updated_at)).collect();
        assert_eq!(names, [("A", 3, 3), ("Z", 2, 2), ("B", 1, 4)]);
        assert_eq!(mode(&dir.path().join("index.json")), 0o600);
    }
}
