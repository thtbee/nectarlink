// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Finding, pairing and reaching devices, and their switches, power and links.

use crate::*;

/// `nectarlink id`: prints this device's ID and addresses.
pub(crate) async fn id(node: &Node) -> Result<()> {
    say!("Device ID: {}", node.device_id());
    for addr in node.direct_addrs().await {
        say!("Address:   {addr}");
    }
    Ok(())
}

/// `nectarlink join`: pairs with a device by its pairing link.
pub(crate) async fn join(node: &Node, link: &str) -> Result<()> {
    say!("Pairing…");
    node.pairing_join(link).await.context("pairing failed")?;
    say!("✓ Paired.");
    Ok(())
}

/// `nectarlink nearby`: lists the devices on this network.
pub(crate) async fn look_nearby(node: &Node, wait: u64) -> Result<()> {
    say!("Looking for devices on this network for {wait}s…");
    node.set_discovery_fast(true);
    tokio::time::sleep(Duration::from_secs(wait)).await;
    let found = node.discovered_devices();
    if found.is_empty() {
        say!("No devices found. Make sure the other device is showing its pairing screen.");
    }
    for d in found {
        say!("{}  {}", d.id, d.name.as_deref().unwrap_or("(unnamed)"));
    }
    Ok(())
}

/// `nectarlink devices`: lists the paired devices, then the LocalSend ones.
pub(crate) async fn list(node: &Node, wait: u64) -> Result<()> {
    tokio::time::sleep(Duration::from_secs(wait)).await;
    let devices = node.paired_devices()?;
    let localsend = node.localsend_peers();
    if devices.is_empty() && localsend.is_empty() {
        say!("No paired devices. Run `nectarlink pair` to pair one.");
    }
    for d in devices {
        print_device(&d);
    }
    for p in localsend {
        say!(
            "{:<24} {:<10} LocalSend ({}://{}:{})  {}",
            p.alias,
            p.device_type,
            p.protocol,
            p.ip,
            p.port,
            p.id
        );
    }
    Ok(())
}

/// `nectarlink ring`: rings a paired device, or stops it.
pub(crate) async fn ring(node: &Node, device: &str, off: bool) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    node.ring(id, !off).await.context("ring failed")?;
    say!("{}", if off { "Stopped ringing." } else { "Ringing…" });
    Ok(())
}

/// `nectarlink connect`: tells a device where to reach this one and waits for it.
pub(crate) async fn connect(node: &Node, device: &str, addrs: &[SocketAddr]) -> Result<()> {
    let id = resolve(node, device)?;
    node.add_known_addrs(id, addrs);
    wait_until_online(node, id).await?;
    say!("✓ Connected.");
    Ok(())
}

/// `nectarlink unpair`: unpairs a device.
pub(crate) async fn unpair(node: &Node, device: &str) -> Result<()> {
    let id = resolve(node, device)?;
    node.unpair(id).await?;
    say!("✓ Unpaired.");
    Ok(())
}

/// `nectarlink toggle`: lists what a paired device is allowed to do.
pub(crate) async fn list_toggles(node: &Node, device: &str) -> Result<()> {
    let id = resolve(node, device)?;
    for (name, on) in node.device_toggles(id)? {
        say!("{name:<16} {}", if on { "on" } else { "off" });
    }
    Ok(())
}

/// `nectarlink toggle`: turns one of a paired device's switches on, off or over.
pub(crate) async fn set_toggle(node: &Node, device: &str, name: &str, state: &Option<OnOff>) -> Result<()> {
    let id = resolve(node, device)?;
    let current = node.device_toggles(id)?.into_iter().find(|(n, _)| *n == name).map(|(_, on)| on);
    let Some(current) = current else { bail!("unknown toggle {name:?}; run without a name to list them") };
    let on = match state {
        Some(OnOff::On) => true,
        Some(OnOff::Off) => false,
        None => !current,
    };
    node.set_device_toggle(id, name, on)?;
    say!("{name} is now {}", if on { "on" } else { "off" });
    Ok(())
}

/// `nectarlink power`: locks a paired PC, or puts it to sleep.
pub(crate) async fn power(node: &Node, device: &str, action: &PowerArg) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    let action = match action {
        PowerArg::Lock => PowerAction::Lock,
        PowerArg::Sleep => PowerAction::Sleep,
        PowerArg::Hibernate => PowerAction::Hibernate,
        PowerArg::Shutdown => PowerAction::Shutdown,
    };
    node.pc_power(id, action).await.context("the PC didn't do it")?;
    say!("Done.");
    Ok(())
}

/// `nectarlink wake`: wakes a paired PC with Wake-on-LAN.
pub(crate) async fn wake(node: &Node, device: &str) -> Result<()> {
    let id = resolve(node, device)?;
    if node.wake_info(id)?.is_none() {
        let mut events = node.events();
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if let Ok(NodeEvent::WakeInfoChanged { device: d, can_wake: true }) = events.recv().await
                    && d == id
                {
                    break;
                }
            }
        })
        .await;
    }
    let info = node
        .wake_info(id)?
        .context("no Wake-on-LAN addresses stored for this PC (connect to it once with `pc_actions` on)")?;
    node.wake(id).await.context("wake failed")?;
    let bcasts = if info.broadcasts.is_empty() {
        "255.255.255.255".to_owned()
    } else {
        format!("{}, 255.255.255.255", info.broadcasts.join(", "))
    };
    say!(
        "Sent Wake-on-LAN magic packets for {} ({} adapter{} -> {}).",
        device,
        info.macs.len(),
        if info.macs.len() == 1 { "" } else { "s" },
        bcasts,
    );
    Ok(())
}

/// `nectarlink open`: opens a link on a paired device.
pub(crate) async fn open(node: &Node, device: &str, url: &str, at_seconds: &Option<u32>) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    let resolved =
        nectarlink_core::extract_handoff_link(url).map(|h| h.url).unwrap_or_else(|| url.to_owned());
    let final_url = match at_seconds {
        Some(secs) => nectarlink_core::with_video_timestamp(&resolved, *secs),
        None => resolved,
    };
    node.open_link(id, final_url).await.context("the link didn't open")?;
    say!("Opened.");
    Ok(())
}
