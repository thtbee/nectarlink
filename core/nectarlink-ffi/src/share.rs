// SPDX-License-Identifier: MPL-2.0
//! For an iPhone's share sheet, a process of its own with little memory: it sends to the
//! PC with a key the app gave it, without a node or a database
//! (docs/protocol/send-helper.md).

use std::{net::SocketAddr, sync::OnceLock};

use nectarlink_core::send_helper as sheet;

use super::*;

/// The runtime of everything here, started with the first connection. One thread: iOS ends
/// a share sheet that uses much.
fn runtime() -> Result<&'static Runtime> {
    static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
    let start = || {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .max_blocking_threads(2)
            .thread_name("nectarlink-share")
            .enable_all()
            .build()
            .ok()
    };
    RUNTIME
        .get_or_init(start)
        .as_ref()
        .ok_or_else(|| NectarlinkError::Internal { reason: "can't start a thread".into() })
}

async fn run<T: Send + 'static>(fut: impl Future<Output = core::Result<T>> + Send + 'static) -> Result<T> {
    match runtime()?.spawn(fut).await {
        Ok(done) => Ok(done?),
        Err(_) => Err(NectarlinkError::Internal { reason: "sending stopped".into() }),
    }
}

/// A key of the share sheet's own for one PC. The app makes it, keeps `secret` where the
/// share sheet can read it (the Keychain, on this device only) and gives the PC the other
/// half with `set_share_key`.
#[derive(Debug, uniffi::Object)]
pub struct ShareKey(sheet::HelperKey);

#[uniffi::export]
impl ShareKey {
    /// A new one.
    #[uniffi::constructor]
    pub fn generate() -> Arc<Self> {
        Arc::new(Self(sheet::HelperKey::generate()))
    }

    /// One kept as its 32 bytes from `secret`; none for anything else.
    #[uniffi::constructor]
    pub fn from_secret(secret: Vec<u8>) -> Result<Arc<Self>> {
        let secret: [u8; 32] =
            secret.try_into().map_err(|_| NectarlinkError::Internal { reason: "not a key".into() })?;
        Ok(Arc::new(Self(sheet::HelperKey::from_secret(secret))))
    }

    /// Only for the Keychain.
    pub fn secret(&self) -> Vec<u8> {
        self.0.secret().to_vec()
    }

    /// What the PC gets.
    pub fn public_half(&self) -> String {
        self.0.public().to_string()
    }
}

/// A file the user shared.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SharedFile {
    pub path: String,
    /// Its name on the PC.
    pub name: String,
    /// The shared folder it's in, with its own name first (`Trip/Day 1`).
    pub folder: Option<String>,
}

/// Hears how far `ShareSender.send_files` is, on a thread of its own. Quick, please.
#[uniffi::export(with_foreign)]
pub trait ShareProgress: Send + Sync {
    /// The bytes the PC has or is getting, and all there are.
    fn sent(&self, bytes: u64, total: u64);
}

/// The share sheet's connection to one PC.
#[derive(Debug, uniffi::Object)]
pub struct ShareSender(Arc<sheet::ShareSender>);

#[uniffi::export]
impl ShareSender {
    /// Connects to the PC `pc_id` at whichever of `addresses` answers (`1.2.3.4:5678`; any
    /// that can't be read are skipped). `NotPaired` comes from the first thing sent when the
    /// PC doesn't know the key (any more), `Offline` when it isn't on this network or too
    /// old: the app sends it then.
    #[uniffi::constructor]
    pub async fn connect(
        key: Arc<ShareKey>,
        pc_id: String,
        addresses: Vec<String>,
        within_ms: u32,
    ) -> Result<Arc<Self>> {
        let pc = parse_id(&pc_id)?;
        let addrs: Vec<SocketAddr> = addresses.iter().filter_map(|a| a.parse().ok()).collect();
        let within = Duration::from_millis(within_ms.into());
        let sender =
            run(async move { sheet::ShareSender::connect(&key.0, pc, &addrs, within).await }).await?;
        Ok(Arc::new(Self(Arc::new(sender))))
    }

    /// Puts `text` on the PC's clipboard, once however often it's sent with this `id` (letters,
    /// digits, `-`, `_` and `/`). The app finishes it with the same one (`finish_shared_text`).
    pub async fn send_text(&self, id: String, text: String) -> Result<()> {
        let sender = self.0.clone();
        run(async move { sender.send_text(&id, &text).await }).await
    }

    /// Opens `url` on the PC, once in the same way.
    pub async fn send_link(&self, id: String, url: String, title: Option<String>) -> Result<()> {
        let sender = self.0.clone();
        run(async move { sender.send_link(&id, &url, title.as_deref()).await }).await
    }

    /// Sends `files` as the transfer `id` and returns once the PC saved them. What this
    /// doesn't finish, the app does with the same ID (`finish_shared_files`), from where it
    /// stopped, and nothing arrives twice. An ID that starts with `app_` keeps them off the
    /// PC's clipboard, as `send_files_from_app` does.
    pub async fn send_files(
        &self,
        id: String,
        files: Vec<SharedFile>,
        progress: Arc<dyn ShareProgress>,
    ) -> Result<()> {
        let sender = self.0.clone();
        let files: Vec<_> = files
            .into_iter()
            .map(|f| sheet::SharedFile { path: f.path.into(), name: f.name, folder: f.folder })
            .collect();
        run(async move { sender.send_files(&id, &files, |sent, total| progress.sent(sent, total)).await })
            .await
    }

    /// Ends whatever is being sent, now; it fails with `Internal`. From any thread.
    pub fn stop(&self) {
        self.0.stop();
    }

    /// Ends the connection. Always, before the share sheet closes. (Not `close`: every object
    /// has one of those in Kotlin.)
    pub async fn disconnect(&self) {
        let sender = self.0.clone();
        let _ = run(async move {
            sender.close().await;
            Ok(())
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_key_is_the_same_key() {
        let key = ShareKey::generate();
        let kept = ShareKey::from_secret(key.secret()).unwrap();
        assert_eq!(key.public_half(), kept.public_half());
        assert!(ShareKey::from_secret(vec![1; 31]).is_err());
        let printed = format!("{key:?}");
        assert!(!printed.contains(&key.public_half()) && printed.len() < 40, "{printed}");
    }

    #[tokio::test]
    async fn a_pc_that_is_not_there_is_offline() {
        let key = ShareKey::generate();
        let pc = ShareKey::generate().public_half();
        let nowhere = vec!["127.0.0.1:9".into(), "not an address".into()];
        let tried = ShareSender::connect(key, pc, nowhere, 300).await;
        assert!(matches!(tried, Err(NectarlinkError::Offline)), "{tried:?}");
    }
}
