// SPDX-License-Identifier: MPL-2.0
//! The share sheet's own small sender: no node, no database, no discovery. It holds one
//! connection to one PC and little memory, as its system ends it past about 120 MB.

use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use bytes::Bytes;
use iroh::{
    Endpoint, EndpointAddr, RelayMode, SecretKey,
    endpoint::{Connection, PortmapperConfig, QuicTransportConfig, RecvStream, SendStream, VarInt, presets},
};
use nectarlink_protocol::{
    ALPN_SEND, DeviceId, Envelope,
    messages::{
        ClipSet, FileEntry, FilesAccept, FilesOffer, LinkOpen, StreamHeader, files, send_helper, types,
    },
    read_frame, write_frame,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::sync::CancellationToken;

use crate::{Error, Result, session::CLOSE_NORMAL, transfer::safe_file_name};

/// What's read of a file at once.
const BLOCK: usize = 256 * 1024;
/// What may be on its way at once.
const SEND_WINDOW: u64 = 4 * 1024 * 1024;
/// How long the PC may take for a text or a link.
const NOTE_WITHIN: Duration = Duration::from_secs(20);
/// How long a PC that takes no more of a file has to say why.
const SAYS_WHY_WITHIN: Duration = Duration::from_secs(2);

/// A key for one PC. The share sheet keeps the secret half; the PC gets the other.
pub struct HelperKey {
    secret: zeroize::Zeroizing<[u8; 32]>,
    public: DeviceId,
}

/// Never prints the secret.
impl std::fmt::Debug for HelperKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HelperKey").finish_non_exhaustive()
    }
}

impl HelperKey {
    pub fn generate() -> Self {
        Self::from_secret(rand::random())
    }

    pub fn from_secret(secret: [u8; 32]) -> Self {
        let public = crate::device_id(&SecretKey::from_bytes(&secret).public());
        Self { secret: secret.into(), public }
    }

    pub fn secret(&self) -> &[u8; 32] {
        &self.secret
    }

    pub fn public(&self) -> DeviceId {
        self.public
    }
}

/// A file from the share sheet.
#[derive(Debug, Clone)]
pub struct SharedFile {
    pub path: PathBuf,
    /// Its name on the PC.
    pub name: String,
}

/// A connection of the share sheet to the PC its app is paired with.
#[derive(Debug)]
pub struct ShareSender {
    endpoint: Endpoint,
    conn: Connection,
    stop: CancellationToken,
}

impl ShareSender {
    /// Connects to `pc` at one of `addrs` within `within`. [`Error::NotPaired`] when the PC
    /// doesn't know the key (any more), [`Error::Offline`] when it isn't there, isn't on
    /// this network, or is too old for this.
    pub async fn connect(
        key: &HelperKey,
        pc: DeviceId,
        addrs: &[SocketAddr],
        within: Duration,
    ) -> Result<Self> {
        let endpoint = bind(key).await?;
        let addr = addrs.iter().fold(EndpointAddr::new(crate::public_key(&pc)?), |to, a| to.with_ip_addr(*a));
        match tokio::time::timeout(within, endpoint.connect(addr, ALPN_SEND)).await {
            Ok(Ok(conn)) => Ok(Self { endpoint, conn, stop: CancellationToken::new() }),
            _ => {
                endpoint.close().await;
                Err(Error::Offline)
            }
        }
    }

    /// Ends whatever is being sent, now.
    pub fn stop(&self) {
        self.stop.cancel();
    }

    pub async fn close(&self) {
        self.stop.cancel();
        self.conn.close(VarInt::from_u32(CLOSE_NORMAL), b"done");
        self.endpoint.close().await;
    }

    /// Puts `text` on the PC's clipboard.
    pub async fn send_text(&self, text: &str) -> Result<()> {
        let clip =
            ClipSet { text: text.to_owned(), html: None, rtf: None, sensitive: false, no_history: false };
        self.send_note(Envelope::new(types::CLIP_SET, &clip)?).await
    }

    /// Opens `url` on the PC.
    pub async fn send_link(&self, url: &str, title: Option<&str>) -> Result<()> {
        let link = LinkOpen { url: url.to_owned(), title: title.map(str::to_owned) };
        self.send_note(Envelope::new(types::LINK_OPEN, &link)?).await
    }

    async fn send_note(&self, note: Envelope) -> Result<()> {
        let run = async {
            let (mut send, mut recv) =
                self.open(send_helper::SERVICE, send_helper::OP_NOTE, send_helper::VERSION).await?;
            write_frame(&mut send, &note.to_cbor()).await.map_err(|_| self.ended())?;
            let _ = send.finish();
            self.answer(&mut recv).await?.expect(types::OK)?;
            Ok(())
        };
        self.or_stopped(async { tokio::time::timeout(NOTE_WITHIN, run).await.unwrap_or(Err(Error::Timeout)) })
            .await
    }

    /// Sends `files` as the transfer `id`, from where an earlier try with that ID stopped.
    /// The app uses the same ID, so it can finish what this doesn't. `progress` hears the
    /// bytes the PC has or is getting, and all there are.
    pub async fn send_files(
        &self,
        id: &str,
        files: &[SharedFile],
        progress: impl Fn(u64, u64) + Send + Sync,
    ) -> Result<()> {
        self.or_stopped(self.send_files_now(id, files, progress)).await
    }

    async fn send_files_now(
        &self,
        id: &str,
        files: &[SharedFile],
        progress: impl Fn(u64, u64) + Send + Sync,
    ) -> Result<()> {
        let mut entries = Vec::with_capacity(files.len());
        for file in files {
            let size = tokio::fs::metadata(&file.path).await?.len();
            entries.push(FileEntry { name: safe_file_name(&file.name), size, folder: None, blake3: None });
        }
        let offer = FilesOffer {
            id: id.to_owned(),
            files: entries,
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        if !offer.is_valid() {
            return Err(Error::Protocol("invalid files to send".into()));
        }
        let all = offer.total_size();
        let (mut send, mut recv) = self.open(files::SERVICE, files::OP_SEND, files::VERSION).await?;
        write_frame(&mut send, &Envelope::new(files::OFFER, &offer)?.to_cbor())
            .await
            .map_err(|_| self.ended())?;
        let accept: FilesAccept = self.answer(&mut recv).await?.expect_body(files::ACCEPT)?;
        if accept.have.len() != files.len() {
            return Err(Error::Protocol("a bad answer to the offer".into()));
        }
        let mut done = 0;
        for ((file, entry), have) in files.iter().zip(&offer.files).zip(&accept.have) {
            let from = (*have).min(entry.size);
            done += from;
            progress(done, all);
            if from < entry.size {
                let sent = |n| progress(done + n, all);
                if !send_file(&mut send, file, from, entry.size - from, sent).await? {
                    // It stopped taking them, and says why if it still can.
                    let said = tokio::time::timeout(SAYS_WHY_WITHIN, self.answer(&mut recv)).await;
                    said.unwrap_or(Err(Error::Offline))?.expect(files::DONE)?;
                    return Err(Error::Offline);
                }
                done += entry.size - from;
            }
        }
        let _ = send.finish();
        self.answer(&mut recv).await?.expect(files::DONE)?;
        Ok(())
    }

    async fn open(&self, svc: &str, op: &str, v: u32) -> Result<(SendStream, RecvStream)> {
        let (mut send, recv) = self.conn.open_bi().await.map_err(|_| self.ended())?;
        let header = StreamHeader { svc: svc.into(), op: op.into(), v };
        write_frame(&mut send, &Envelope::new(types::STREAM, &header)?.to_cbor())
            .await
            .map_err(|_| self.ended())?;
        Ok((send, recv))
    }

    /// The PC's next answer. It can take as long as it needs to save many gigabytes.
    async fn answer(&self, recv: &mut RecvStream) -> Result<Envelope> {
        match read_frame(recv).await {
            Ok(Some(bytes)) => Ok(Envelope::from_cbor(&bytes)?),
            _ => Err(self.ended()),
        }
    }

    /// Why the connection is over, or the stream with it.
    fn ended(&self) -> Error {
        if crate::node::closed_as_unpaired(&self.conn) { Error::NotPaired } else { Error::Offline }
    }

    async fn or_stopped<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::select! {
            biased;
            () = self.stop.cancelled() => Err(Error::Cancelled),
            done = work => done,
        }
    }
}

/// Sends `left` bytes of `file` from `from`; what it sent, each time through `sent`. False
/// when the other side takes no more.
async fn send_file(
    send: &mut SendStream,
    file: &SharedFile,
    from: u64,
    left: u64,
    sent: impl Fn(u64),
) -> Result<bool> {
    let mut source = tokio::fs::File::open(&file.path).await?;
    source.seek(std::io::SeekFrom::Start(from)).await?;
    let mut done = 0;
    while done < left {
        let mut block = vec![0; BLOCK.min(usize::try_from(left - done).unwrap_or(BLOCK))];
        // It got shorter since it was offered: nothing whole can come of it.
        source.read_exact(&mut block).await?;
        done += block.len() as u64;
        if send.write_chunk(Bytes::from(block)).await.is_err() {
            return Ok(false);
        }
        sent(done);
    }
    Ok(true)
}

async fn bind(key: &HelperKey) -> Result<Endpoint> {
    let transport = QuicTransportConfig::builder()
        .max_idle_timeout(Some(Duration::from_secs(20).try_into().expect("fits a QUIC varint")))
        .keep_alive_interval(Duration::from_secs(5))
        .send_window(SEND_WINDOW)
        .build();
    let builder = Endpoint::builder(presets::Minimal)
        .crypto_provider(crate::tls::provider())
        .secret_key(SecretKey::from_bytes(&key.secret))
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .transport_config(transport)
        .clear_ip_transports();
    let any = if crate::loopback::only() { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
    let mut builder = builder.bind_addr(SocketAddr::from((any, 0))).map_err(crate::error::net)?;
    if !crate::loopback::only() {
        // A PC may have only an IPv6 address here; without IPv6 it goes on without.
        builder = builder
            .bind_addr_with_opts(
                SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
                iroh::endpoint::BindOpts::default().set_is_required(false),
            )
            .map_err(crate::error::net)?;
    }
    builder.bind().await.map_err(crate::error::net)
}
