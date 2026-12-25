// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(crate) fn parse_phone_toggle_value(id: &str, raw: &str) -> Result<nectarlink_core::PhoneToggleValue> {
    use nectarlink_core::PhoneToggleValue as V;
    let s = raw.trim().to_ascii_lowercase();
    match id {
        "dnd" | "flashlight" | "wifi" | "bluetooth" => match s.as_str() {
            "on" | "true" | "1" => Ok(V::Bool(true)),
            "off" | "false" | "0" => Ok(V::Bool(false)),
            _ => bail!("{id} takes `on` or `off`"),
        },
        "ringer" => match s.as_str() {
            "ring" | "vibrate" | "silent" => Ok(V::Mode(s)),
            _ => bail!("ringer takes `ring`, `vibrate`, or `silent`"),
        },
        "volume" | "brightness" => {
            let level: u8 = s
                .trim_end_matches('%')
                .parse()
                .ok()
                .filter(|&v| v <= 100)
                .with_context(|| format!("{id} takes 0..=100"))?;
            Ok(V::Level(level))
        }
        _ => bail!(
            "unknown toggle {id:?}; expected dnd, ringer, flashlight, volume, brightness, wifi or bluetooth"
        ),
    }
}

pub(crate) fn parse_id(s: &str) -> Result<DeviceId> {
    s.parse().with_context(|| format!("{s:?} is not a device ID"))
}

pub(crate) fn parse_progress(s: &str) -> Result<(u32, u32)> {
    let (cur, max) = s.split_once('/').with_context(|| format!("--progress takes <cur>/<max>, got {s:?}"))?;
    let cur: u32 = cur.trim().parse().with_context(|| format!("invalid progress value: {cur:?}"))?;
    let max: u32 = max.trim().parse().with_context(|| format!("invalid progress max: {max:?}"))?;
    if max == 0 {
        bail!("--progress max must be at least 1");
    }
    Ok((cur.min(max), max))
}

pub(crate) fn parse_hex_color(s: &str) -> Result<u32> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("color must be #RRGGBB (6 hex digits), got {s:?}");
    }
    Ok(u32::from_str_radix(hex, 16)?)
}

pub(crate) fn parse_segments(s: &str) -> Result<Vec<LiveSegment>> {
    let mut out = Vec::new();
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (len_str, color) = match part.split_once(':') {
            Some((l, c)) => (l, Some(parse_hex_color(c)?)),
            None => (part, None),
        };
        let length: u32 =
            len_str.trim().parse().with_context(|| format!("invalid segment length: {len_str:?}"))?;
        if length == 0 {
            bail!("segment length must be greater than 0");
        }
        out.push(LiveSegment { length, color });
    }
    if out.is_empty() {
        bail!("--segments requires at least one segment");
    }
    Ok(out)
}

pub(crate) fn parse_points(s: &str) -> Result<Vec<LivePoint>> {
    let mut out = Vec::new();
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (pos_str, color) = match part.split_once(':') {
            Some((p, c)) => (p, Some(parse_hex_color(c)?)),
            None => (part, None),
        };
        let position: u32 =
            pos_str.trim().parse().with_context(|| format!("invalid point position: {pos_str:?}"))?;
        out.push(LivePoint { position, color });
    }
    if out.is_empty() {
        bail!("--points requires at least one point");
    }
    Ok(out)
}

pub(crate) fn parse_update_step(s: &str) -> Result<(u64, u32)> {
    let (delay_str, prog_str) =
        s.split_once(':').with_context(|| format!("--update takes <delay-ms>:<progress>, got {s:?}"))?;
    let delay_ms: u64 =
        delay_str.trim().parse().with_context(|| format!("invalid update delay in ms: {delay_str:?}"))?;
    let progress: u32 =
        prog_str.trim().parse().with_context(|| format!("invalid update progress: {prog_str:?}"))?;
    Ok((delay_ms, progress))
}
