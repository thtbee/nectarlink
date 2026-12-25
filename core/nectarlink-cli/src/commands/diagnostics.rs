// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Link tests and what a device offers.

use crate::*;

/// `nectarlink link-test`: measures the round trip and speed to a paired device.
pub(crate) async fn link_test(node: &Node, device: &Option<String>, over_relay: bool) -> Result<()> {
    let id = match device {
        Some(device) => resolve(node, device)?,
        None => match node.paired_devices()?.as_slice() {
            [one] => one.id,
            [] => bail!("no paired device; pair one first"),
            _ => bail!("more than one device is paired; name the one to test"),
        },
    };
    wait_until_online(node, id).await?;
    if over_relay {
        say!("Over the internet the speed test can use up to 256 MiB of mobile data.");
    }
    say!("Testing…");
    let test = node.link_test(id, over_relay).await.context("link test failed")?;
    say!("{}", link_test_line(&test));
    Ok(())
}

/// `nectarlink caps`: shows which features work with a paired device.
pub(crate) async fn caps(node: &Node, device: &str, wait: u64) -> Result<()> {
    let id = resolve(node, device)?;
    if wait > 0 && tokio::time::timeout(Duration::from_secs(wait), wait_until_online(node, id)).await.is_err()
    {
        say!("(not connected; showing what the device offered last time)");
    }
    print_capabilities(node, id)?;
    Ok(())
}
