// SPDX-License-Identifier: GPL-3.0-or-later
//! Files, voice recordings and photos.

use std::path::Path;

use crate::*;

/// `nectarlink send`: sends files to a paired device or a LocalSend one.
pub(crate) async fn send(cli: &Cli, node: &Node, device: &str, files: &[PathBuf], open: bool) -> Result<()> {
    let (id, is_localsend) = resolve_send_target(node, device, cli.localsend_port).await?;
    if !is_localsend {
        wait_until_online(node, id).await?;
    }
    send_files(node, id, files, open).await?;
    Ok(())
}

/// `nectarlink record`: sends a voice recording to a paired PC, as a phone.
pub(crate) async fn record(
    cli: &Cli,
    node: &Node,
    device: &str,
    duration: u32,
    file: &Option<PathBuf>,
    markers: &[String],
) -> Result<()> {
    if !cli.as_phone {
        bail!("voice recordings are sent by phones: add --as-phone");
    }
    let parsed_markers: Vec<nectarlink_core::RecordingMarker> =
        markers.iter().map(|s| parse_recording_marker(s)).collect::<Result<Vec<_>>>()?;
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    send_recording(node, id, duration, file.as_deref(), parsed_markers).await?;
    Ok(())
}

/// `nectarlink photos`: shows paired phones' new photos as this PC would.
pub(crate) async fn watch_photos(cli: &Cli, node: &Node) -> Result<()> {
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::PHOTOS_SHOW.into());
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    watch(node, true).await?;
    Ok(())
}

/// `nectarlink photos`: browses a paired phone's gallery.
pub(crate) async fn photos(cli: &Cli, node: &Node, device: &str, action: &Option<PhotosArg>) -> Result<()> {
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::PHOTOS_SHOW.into());
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    match action.as_ref().unwrap_or(&PhotosArg::List { album: None, before: None, limit: 30 }) {
        PhotosArg::Albums => {
            for a in node.photo_albums(id).await.context("can't list albums")? {
                println!(
                    "{:<24} {:>5}  {} (cover {})",
                    a.id,
                    a.count,
                    a.name,
                    a.cover.as_deref().unwrap_or("-")
                );
            }
        }
        PhotosArg::List { album, before, limit } => {
            for item in node
                .photo_list(id, album.clone(), before.clone(), *limit)
                .await
                .context("can't list photos")?
            {
                let dim = if item.width > 0 && item.height > 0 {
                    format!(" {}x{}", item.width, item.height)
                } else {
                    String::new()
                };
                let dur =
                    item.duration.map(|ms| format!(" video {}", clock(u64::from(ms)))).unwrap_or_default();
                let alb = item.album.map(|a| format!(" [{a}]")).unwrap_or_default();
                println!(
                    "{:<18} {:>9} B  {}  {}{}{}{}",
                    item.id, item.size, item.date, item.name, dim, dur, alb
                );
            }
        }
        PhotosArg::Thumbs { ids, out } => {
            let dir = out.clone().unwrap_or_else(|| PathBuf::from("."));
            std::fs::create_dir_all(&dir).context("can't create output directory")?;
            let thumbs = node.photo_thumbs(id, ids.clone()).await.context("can't fetch thumbnails")?;
            for t in thumbs {
                let safe = t.id.replace([':', '/', '\\'], "-");
                let path = dir.join(format!("{safe}.jpg"));
                std::fs::write(&path, &t.data).context("can't write thumbnail")?;
                println!("{} ({} B) -> {}", t.id, t.data.len(), path.display());
            }
        }
        PhotosArg::Get { ids } => {
            let mut events = node.events();
            let transfer_id = node.fetch_photos(id, ids.clone()).await.context("can't download photos")?;
            loop {
                match events.recv().await {
                    Ok(NodeEvent::Transfer(t)) if t.id == transfer_id => match t.state {
                        TransferState::Done { saved } => {
                            for path in saved {
                                println!("{}", path.display());
                            }
                            break;
                        }
                        TransferState::Failed(why) => bail!("download failed: {why:?}"),
                        TransferState::Cancelled => bail!("download cancelled"),
                        _ => {}
                    },
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => bail!("node stopped"),
                }
            }
        }
    }
    Ok(())
}

/// `nectarlink photo`: announces a picture as a photo just taken, as a phone.
pub(crate) async fn serve_photo(
    cli: &Cli,
    node: &Node,
    path: &Path,
    preview: &Option<PathBuf>,
) -> Result<()> {
    if !cli.as_phone {
        bail!("photos come from phones: add --as-phone");
    }
    let thumb = preview.as_deref().map(std::fs::read).transpose().context("can't read the preview")?;
    let size = std::fs::metadata(path).context("can't read the picture")?.len();
    let _ = PHOTO.set(path.to_owned());
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::PHOTOS_READ.into());
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    // Only connected PCs hear of it.
    let first = node.paired_devices()?.first().map(|d| d.id).context("pair with a PC first")?;
    wait_until_online(node, first).await?;
    let name = nectarlink_core::safe_file_name(&path.to_string_lossy());
    let taken = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs() as i64;
    node.photo_taken(nectarlink_core::Photo {
        id: PHOTO_ID.into(),
        screenshot: name.to_ascii_lowercase().contains("screenshot"),
        name,
        size,
        taken,
        thumb: thumb.unwrap_or_default(),
    })
    .await
    .context("can't announce it")?;
    println!("Announced to connected PCs that show photos.");
    watch(node, false).await?;
    Ok(())
}
