//! Persistent private drafts. Windows only: the entire JSON database is sealed
//! using current-user DPAPI before it ever reaches disk. No credentials or
//! message content are logged. All filesystem access happens off the UI thread.
use std::{
    collections::HashMap, fs, path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender, Sender},
    thread, time::Duration,
};
use serde::{Deserialize, Serialize};

const MAX_ACCOUNTS: usize = 8;
pub const MAX_DRAFTS: usize = 48;
pub const MAX_TEXT_BYTES: usize = 32 * 1024;
const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
const ENTROPY: &[u8] = b"mattermost-lite-drafts-v1";

#[derive(Serialize, Deserialize, Default)]
struct Document {
    version: u8,
    accounts: HashMap<String, HashMap<String, String>>,
}

pub enum Response {
    Loaded { account: String, drafts: HashMap<String, String> },
    Failed(String),
}
enum Request {
    Load(String),
    Save { account: String, drafts: HashMap<String, String> },
    Clear(String),
    Flush(Sender<()>),
}

/// No plaintext disk I/O is possible when compiled for a non-Windows system.
pub struct DraftStore {
    tx: SyncSender<Request>,
    rx: Receiver<Response>,
}
impl DraftStore {
    pub fn start() -> Self {
        let (tx, input) = mpsc::sync_channel::<Request>(8);
        let (output, rx) = mpsc::channel::<Response>();
        thread::spawn(move || {
            let loaded = read_document();
            let mut document = match loaded {
                Ok(db) => db,
                Err(_) => {
                    let _ = output.send(Response::Failed(
                        "Зашифрованные черновики недоступны: запись на диск отключена".into()));
                    // Don't destroy an unreadable database by writing an empty one.
                    let mut blocked = true;
                    while let Ok(cmd) = input.recv() {
                        match cmd {
                            Request::Load(account) => {
                                let _ = output.send(Response::Loaded {
                                    account, drafts: HashMap::new()
                                });
                            }
                            Request::Flush(reply) => { let _ = reply.send(()); }
                            Request::Clear(_) | Request::Save { .. } => { blocked = true; }
                        }
                    }
                    let _ = blocked;
                    return;
                }
            };
            while let Ok(cmd) = input.recv() {
                match cmd {
                    Request::Load(account) => {
                        let drafts = document.accounts.get(&account)
                            .cloned().unwrap_or_default();
                        let _ = output.send(Response::Loaded { account, drafts });
                    }
                    Request::Save { account, drafts } => {
                        if !valid_account(&account) { continue; }
                        if !document.accounts.contains_key(&account)
                            && document.accounts.len() >= MAX_ACCOUNTS {
                            let _ = output.send(Response::Failed(
                                "Достигнут лимит учётных записей черновиков".into()));
                            continue;
                        }
                        let filtered = filter_drafts(drafts);
                        if filtered.is_empty() {
                            document.accounts.remove(&account);
                        } else {
                            document.accounts.insert(account, filtered);
                        }
                        if write_document(&document).is_err() {
                            let _ = output.send(Response::Failed(
                                "Не удалось зашифровать или сохранить черновики".into()));
                        }
                    }
                    Request::Clear(account) => {
                        document.accounts.remove(&account);
                        if write_document(&document).is_err() {
                            let _ = output.send(Response::Failed(
                                "Не удалось удалить сохранённые черновики".into()));
                        }
                    }
                    Request::Flush(reply) => { let _ = reply.send(()); }
                }
            }
        });
        Self { tx, rx }
    }

    pub fn load(&self, account: String) {
        let _ = self.tx.try_send(Request::Load(account));
    }
    /// Returns false if worker queue is saturated; caller retries next tick.
    pub fn save(&self, account: String, drafts: HashMap<String, String>) -> bool {
        self.tx.try_send(Request::Save { account, drafts }).is_ok()
    }
    pub fn clear(&self, account: String) {
        let _ = self.tx.send(Request::Clear(account));
    }
    pub fn try_recv(&self) -> Option<Response> { self.rx.try_recv().ok() }
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        if self.tx.send(Request::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_millis(750));
        }
    }
}
impl Drop for DraftStore {
    fn drop(&mut self) { self.flush(); }
}

fn valid_account(account: &str) -> bool {
    !account.is_empty() && account.len() <= 256 && !account.contains('\0')
}
fn valid_id(id: &str) -> bool {
    id.len() >= 4 && id.len() <= 128
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn valid_key(key: &str) -> bool {
    if let Some(id) = key.strip_prefix("c:") { return valid_id(id); }
    if let Some(ids) = key.strip_prefix("t:") {
        if let Some((channel_id, root_id)) = ids.split_once(':') {
            return valid_id(channel_id) && valid_id(root_id);
        }
    }
    false
}
pub fn filter_drafts(drafts: HashMap<String, String>) -> HashMap<String, String> {
    let mut keys: Vec<_> = drafts.into_iter()
        .filter(|(k,v)| valid_key(k) && !v.trim().is_empty()
            && v.len() <= MAX_TEXT_BYTES).collect();
    keys.sort_unstable_by(|a,b| a.0.cmp(&b.0));
    keys.truncate(MAX_DRAFTS);
    keys.into_iter().collect()
}

fn storage_path() -> anyhow::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| anyhow::anyhow!("No local profile directory"))?;
    Ok(PathBuf::from(local).join("MattermostLite").join("drafts.dat"))
}

#[cfg(windows)]
fn read_document() -> anyhow::Result<Document> {
    use windows_dpapi::{decrypt_data, Scope};
    let path = storage_path()?;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Document::default()),
        Err(err) => return Err(err.into())
    };
    anyhow::ensure!(!bytes.is_empty() && bytes.len() <= MAX_FILE_BYTES, "Bad draft file size");
    let clear = decrypt_data(&bytes, Scope::User, Some(ENTROPY))?;
    let doc: Document = serde_json::from_slice(&clear)?;
    anyhow::ensure!(doc.version == 1, "Unsupported draft file version");
    anyhow::ensure!(doc.accounts.len() <= MAX_ACCOUNTS, "Too many accounts");
    Ok(doc)
}
#[cfg(windows)]
fn write_document(doc: &Document) -> anyhow::Result<()> {
    use windows_dpapi::{encrypt_data, Scope};
    let mut snapshot = Document { version: 1, accounts: HashMap::new() };
    for (account, drafts) in &doc.accounts {
        if valid_account(account) && snapshot.accounts.len() < MAX_ACCOUNTS {
            snapshot.accounts.insert(account.clone(), filter_drafts(drafts.clone()));
        }
    }
    let json = serde_json::to_vec(&snapshot)?;
    anyhow::ensure!(json.len() <= MAX_FILE_BYTES / 2, "Drafts too large");
    let encrypted = encrypt_data(&json, Scope::User, Some(ENTROPY))?;
    anyhow::ensure!(encrypted.len() <= MAX_FILE_BYTES, "Encrypted drafts too large");
    let path = storage_path()?;
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, encrypted)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}
#[cfg(not(windows))]
fn read_document() -> anyhow::Result<Document> {
    anyhow::bail!("Protected local drafts are supported on Windows only")
}
#[cfg(not(windows))]
fn write_document(_: &Document) -> anyhow::Result<()> {
    anyhow::bail!("Protected local drafts are supported on Windows only")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_and_validates_private_drafts() {
        let mut items = HashMap::new();
        items.insert("c:channel_1".into(), "Привет".into());
        items.insert("t:channel_1:thread_2".into(), "Ответ".into());
        items.insert("wrong".into(), "should not store".into());
        items.insert("c:oversized".into(), "x".repeat(MAX_TEXT_BYTES + 1));
        let filtered = filter_drafts(items);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered["c:channel_1"], "Привет");
        assert_eq!(filtered["t:channel_1:thread_2"], "Ответ");
        assert!(valid_account("https://example.test|user_1"));
        assert!(!valid_account(""));
    }
    #[cfg(windows)]
    #[test]
    fn windows_user_dpapi_encrypts_round_trip() {
        use windows_dpapi::{encrypt_data, decrypt_data, Scope};
        let plain = b"confidential draft for unit test";
        let sealed = encrypt_data(plain, Scope::User, Some(ENTROPY)).unwrap();
        assert!(!sealed.windows(plain.len()).any(|part| part == plain));
        let restored = decrypt_data(&sealed, Scope::User, Some(ENTROPY)).unwrap();
        assert_eq!(plain.as_slice(), restored.as_slice());
    }
}
