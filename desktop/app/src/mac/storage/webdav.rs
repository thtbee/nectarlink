// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(super) fn handle_propfind(
    req: &HttpRequest,
    stream: &mut TcpStream,
    device: DeviceId,
    cache: &Mutex<DirCache>,
    rel: &str,
) -> bool {
    if is_finder_metadata(rel) {
        return send_empty_status(stream, "404 Not Found");
    }
    let depth = req.headers.get("depth").map(|s| s.trim()).unwrap_or("1");
    let target_entry = if rel.is_empty() {
        StorageEntry { name: String::new(), size: 0, modified: 0, is_dir: true }
    } else {
        match fetch_entry(device, cache, rel) {
            Ok(Some(e)) => e,
            Ok(None) => return send_empty_status(stream, "404 Not Found"),
            Err(status) => return send_empty_status(stream, status),
        }
    };

    let mut xml =
        String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\">\n");
    append_propfind_response(&mut xml, rel, &target_entry);

    if depth != "0" && target_entry.is_dir {
        match fetch_dir(device, cache, rel) {
            Ok(children) => {
                for child in children {
                    let name = child.name.trim_matches('/');
                    if name.is_empty() || name == "." || name == ".." || name.contains('/') {
                        continue;
                    }
                    let child_rel = join_rel(rel, name);
                    append_propfind_response(&mut xml, &child_rel, &child);
                }
            }
            Err(status) => return send_empty_status(stream, status),
        }
    }

    xml.push_str("</D:multistatus>\n");
    send_xml_status(stream, "207 Multi-Status", &xml, &[])
}

fn append_propfind_response(xml: &mut String, rel_path: &str, entry: &StorageEntry) {
    let href = encode_href(rel_path, entry.is_dir);
    let display_name = if rel_path.is_empty() {
        "/".to_owned()
    } else {
        rel_path.rsplit('/').next().unwrap_or(rel_path).to_owned()
    };
    let last_mod = format_rfc1123(entry.modified);
    let created = format_iso8601(entry.modified);
    xml.push_str("  <D:response>\n");
    xml.push_str(&format!("    <D:href>{}</D:href>\n", xml_escape(&href)));
    xml.push_str("    <D:propstat>\n      <D:prop>\n");
    xml.push_str(&format!("        <D:displayname>{}</D:displayname>\n", xml_escape(&display_name)));
    xml.push_str(&format!("        <D:getlastmodified>{last_mod}</D:getlastmodified>\n"));
    xml.push_str(&format!("        <D:creationdate>{created}</D:creationdate>\n"));
    if entry.is_dir {
        xml.push_str("        <D:resourcetype><D:collection/></D:resourcetype>\n");
    } else {
        xml.push_str("        <D:resourcetype/>\n");
        xml.push_str(&format!("        <D:getcontentlength>{}</D:getcontentlength>\n", entry.size));
        xml.push_str(&format!("        <D:getetag>\"{}-{}\"</D:getetag>\n", entry.size, entry.modified));
    }
    xml.push_str("      </D:prop>\n      <D:status>HTTP/1.1 200 OK</D:status>\n    </D:propstat>\n");
    xml.push_str("  </D:response>\n");
}

pub(super) fn handle_get_or_head(
    req: &HttpRequest,
    stream: &mut TcpStream,
    device: DeviceId,
    cache: &Mutex<DirCache>,
    rel: &str,
    head_only: bool,
) -> bool {
    if rel.is_empty() || is_finder_metadata(rel) {
        return send_empty_status(stream, "404 Not Found");
    }
    let entry = match fetch_entry(device, cache, rel) {
        Ok(Some(e)) => e,
        Ok(None) => return send_empty_status(stream, "404 Not Found"),
        Err(status) => return send_empty_status(stream, status),
    };
    if entry.is_dir {
        return send_empty_status(stream, "405 Method Not Allowed");
    }

    let total = entry.size;
    let last_mod = format_rfc1123(entry.modified);
    let etag = format!("\"{}-{}\"", entry.size, entry.modified);

    let (status_line, offset, length, content_range) = if let Some(range_hdr) = req.headers.get("range") {
        match parse_range_header(range_hdr, total) {
            Some((start, end)) => {
                let len = end - start + 1;
                ("206 Partial Content", start, len, Some(format!("bytes {start}-{end}/{total}")))
            }
            None => return send_empty_status(stream, "416 Range Not Satisfiable"),
        }
    } else {
        ("200 OK", 0, total, None)
    };

    let mut resp = format!(
        "HTTP/1.1 {status_line}\r\n\
         Accept-Ranges: bytes\r\n\
         Content-Type: application/octet-stream\r\n\
         Content-Length: {length}\r\n\
         Last-Modified: {last_mod}\r\n\
         ETag: {etag}\r\n"
    );
    if let Some(cr) = content_range {
        resp.push_str(&format!("Content-Range: {cr}\r\n"));
    }
    resp.push_str("\r\n");

    if stream.write_all(resp.as_bytes()).is_err() {
        return false;
    }
    if head_only || length == 0 {
        return true;
    }

    let Some(node) = core_host::node() else { return false };
    let rel_owned = rel.to_owned();
    let res = core_host::host().runtime.block_on(async move {
        let (_, mut recv) = node
            .storage_read_stream(device, &rel_owned, offset, Some(length))
            .await
            .map_err(|e| core_err_to_http(&e))?;
        let mut remaining = length;
        while remaining > 0 {
            let want = (remaining as usize).min(STREAM_READ_CHUNK_BYTES);
            match recv.read_chunk(want).await {
                Ok(Some(chunk)) if !chunk.is_empty() => {
                    let take = chunk.len().min(remaining as usize);
                    stream.write_all(&chunk[..take]).map_err(|_| "500 Internal Server Error")?;
                    remaining -= take as u64;
                }
                // Shorter than promised: closing the connection tells Finder,
                // which would wait for the rest otherwise.
                Ok(_) | Err(_) => return Err("502 Bad Gateway"),
            }
        }
        Ok::<(), &'static str>(())
    });
    res.is_ok()
}

pub(super) fn handle_put(
    req: &HttpRequest,
    stream: &mut TcpStream,
    device: DeviceId,
    cache: &Mutex<DirCache>,
    rel: &str,
) -> bool {
    if rel.is_empty() {
        return send_empty_status(stream, "405 Method Not Allowed");
    }
    if is_finder_metadata(rel) {
        return send_empty_status(stream, "201 Created");
    }
    let Some(node) = core_host::node() else {
        return send_empty_status(stream, "503 Service Unavailable");
    };

    let tmp_holder;
    let source_path: &Path = match &req.body {
        RequestBody::File(f) => f.path(),
        RequestBody::Empty => {
            let Ok(f) = StageFile::create() else {
                return send_empty_status(stream, "500 Internal Server Error");
            };
            tmp_holder = f;
            tmp_holder.path()
        }
        RequestBody::Bytes(b) => {
            let Ok(mut f) = StageFile::create() else {
                return send_empty_status(stream, "500 Internal Server Error");
            };
            if f.file.write_all(b).is_err() || f.file.flush().is_err() {
                return send_empty_status(stream, "500 Internal Server Error");
            }
            tmp_holder = f;
            tmp_holder.path()
        }
    };

    let rel_owned = rel.to_owned();
    let src = source_path.to_owned();
    let res =
        core_host::host().runtime.block_on(async move { node.storage_write(device, &rel_owned, &src).await });
    match res {
        Ok(_) => {
            lock(cache).invalidate(rel);
            send_empty_status(stream, "201 Created")
        }
        Err(e) => send_empty_status(stream, core_err_to_http(&e)),
    }
}

pub(super) fn handle_mkcol(
    stream: &mut TcpStream,
    device: DeviceId,
    cache: &Mutex<DirCache>,
    rel: &str,
) -> bool {
    if rel.is_empty() {
        return send_empty_status(stream, "405 Method Not Allowed");
    }
    if is_finder_metadata(rel) {
        return send_empty_status(stream, "201 Created");
    }
    let Some(node) = core_host::node() else {
        return send_empty_status(stream, "503 Service Unavailable");
    };
    let rel_owned = rel.to_owned();
    let res = core_host::host().runtime.block_on(async move { node.storage_mkdir(device, &rel_owned).await });
    match res {
        Ok(()) => {
            lock(cache).invalidate(rel);
            send_empty_status(stream, "201 Created")
        }
        Err(e) => send_empty_status(stream, core_err_to_http(&e)),
    }
}

pub(super) fn handle_delete(
    stream: &mut TcpStream,
    device: DeviceId,
    cache: &Mutex<DirCache>,
    rel: &str,
) -> bool {
    if rel.is_empty() {
        return send_empty_status(stream, "405 Method Not Allowed");
    }
    if is_finder_metadata(rel) {
        return send_empty_status(stream, "204 No Content");
    }
    let Some(node) = core_host::node() else {
        return send_empty_status(stream, "503 Service Unavailable");
    };
    let rel_owned = rel.to_owned();
    let res = core_host::host()
        .runtime
        .block_on(async move { node.storage_delete(device, &rel_owned, true).await });
    match res {
        Ok(()) => {
            lock(cache).invalidate(rel);
            send_empty_status(stream, "204 No Content")
        }
        Err(e) => send_empty_status(stream, core_err_to_http(&e)),
    }
}

pub(super) fn handle_move(
    req: &HttpRequest,
    stream: &mut TcpStream,
    device: DeviceId,
    cache: &Mutex<DirCache>,
    rel: &str,
) -> bool {
    if rel.is_empty() {
        return send_empty_status(stream, "405 Method Not Allowed");
    }
    let Some(dest_hdr) = req.headers.get("destination") else {
        return send_empty_status(stream, "400 Bad Request");
    };
    let Some(dest_rel) = normalize_uri_path(dest_hdr) else {
        return send_empty_status(stream, "400 Bad Request");
    };
    if dest_rel.is_empty() {
        return send_empty_status(stream, "403 Forbidden");
    }
    if is_finder_metadata(rel) || is_finder_metadata(&dest_rel) {
        return send_empty_status(stream, "201 Created");
    }
    let Some(node) = core_host::node() else {
        return send_empty_status(stream, "503 Service Unavailable");
    };
    // WebDAV replaces what's at the destination unless told `Overwrite: F`
    // (RFC 4918 10.6); an app's safe save on the mount relies on it (#948).
    let replace = !req.headers.get("overwrite").is_some_and(|v| v.trim().eq_ignore_ascii_case("f"));
    let old_owned = rel.to_owned();
    let new_owned = dest_rel.clone();
    let res = core_host::host()
        .runtime
        .block_on(async move { node.storage_rename(device, &old_owned, &new_owned, replace).await });
    match res {
        Ok(()) => {
            let mut c = lock(cache);
            c.invalidate(rel);
            c.invalidate(&dest_rel);
            send_empty_status(stream, "201 Created")
        }
        Err(e) => send_empty_status(stream, core_err_to_http(&e)),
    }
}

pub(super) fn handle_proppatch(stream: &mut TcpStream, rel: &str) -> bool {
    let href = encode_href(rel, false);
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <D:multistatus xmlns:D=\"DAV:\">\n\
           <D:response>\n\
             <D:href>{}</D:href>\n\
             <D:propstat>\n\
               <D:prop/>\n\
               <D:status>HTTP/1.1 200 OK</D:status>\n\
             </D:propstat>\n\
           </D:response>\n\
         </D:multistatus>\n",
        xml_escape(&href)
    );
    send_xml_status(stream, "207 Multi-Status", &xml, &[])
}

pub(super) fn handle_lock(stream: &mut TcpStream, _rel: &str) -> bool {
    let token = "opaquelocktoken:nectarlink-webdav-1";
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <D:prop xmlns:D=\"DAV:\">\n\
           <D:lockdiscovery>\n\
             <D:activelock>\n\
               <D:locktype><D:write/></D:locktype>\n\
               <D:lockscope><D:exclusive/></D:lockscope>\n\
               <D:depth>0</D:depth>\n\
               <D:timeout>Second-3600</D:timeout>\n\
               <D:locktoken><D:href>{token}</D:href></D:locktoken>\n\
             </D:activelock>\n\
           </D:lockdiscovery>\n\
         </D:prop>\n"
    );
    let hdr_val = format!("<{token}>");
    send_xml_status(stream, "200 OK", &xml, &[("Lock-Token", &hdr_val)])
}

fn fetch_dir(
    device: DeviceId,
    cache: &Mutex<DirCache>,
    dir_rel: &str,
) -> Result<Vec<StorageEntry>, &'static str> {
    if let Some(cached) = lock(cache).get_dir(dir_rel) {
        return Ok(cached);
    }
    let Some(node) = core_host::node() else {
        return Err("503 Service Unavailable");
    };
    let rel_owned = dir_rel.to_owned();
    let entries = core_host::host()
        .runtime
        .block_on(async move { node.storage_list(device, &rel_owned).await })
        .map_err(|e| core_err_to_http(&e))?;
    lock(cache).insert_dir(dir_rel.to_owned(), entries.clone());
    Ok(entries)
}

fn fetch_entry(
    device: DeviceId,
    cache: &Mutex<DirCache>,
    rel_path: &str,
) -> Result<Option<StorageEntry>, &'static str> {
    let (parent, name) = match rel_path.rsplit_once('/') {
        Some((p, n)) => (p, n),
        None => ("", rel_path),
    };
    let entries = fetch_dir(device, cache, parent)?;
    Ok(entries.into_iter().find(|e| e.name.trim_matches('/') == name))
}

fn core_err_to_http(error: &nectarlink_core::Error) -> &'static str {
    use nectarlink_core::Error;
    match error {
        Error::Offline | Error::NotPaired => "503 Service Unavailable",
        Error::Denied | Error::Declined | Error::PhoneAway => "403 Forbidden",
        Error::NotFound => "404 Not Found",
        Error::Timeout => "504 Gateway Timeout",
        Error::Unsupported => "501 Not Implemented",
        Error::TooLarge => "413 Payload Too Large",
        _ => "500 Internal Server Error",
    }
}

fn join_rel(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_owned() } else { format!("{parent}/{name}") }
}

pub(super) fn is_finder_metadata(rel_path: &str) -> bool {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    name.starts_with("._")
        || matches!(
            name,
            ".DS_Store"
                | ".localized"
                | ".VolumeIcon.icns"
                | ".Spotlight-V100"
                | ".Trashes"
                | ".fseventsd"
                | ".TemporaryItems"
        )
}

pub(super) fn normalize_uri_path(raw: &str) -> Option<String> {
    let without_scheme = if let Some(rest) = raw.strip_prefix("http://") {
        rest.find('/').map(|idx| &rest[idx..]).unwrap_or("/")
    } else if let Some(rest) = raw.strip_prefix("https://") {
        rest.find('/').map(|idx| &rest[idx..]).unwrap_or("/")
    } else {
        raw
    };
    let path_only = without_scheme.split('?').next().unwrap_or("");
    let decoded = percent_decode(path_only)?;
    let mut segments = Vec::new();
    for seg in decoded.split('/') {
        match seg {
            "" | "." => continue,
            ".." => return None,
            s => segments.push(s),
        }
    }
    Some(segments.join("/"))
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(super) fn encode_href(rel_path: &str, is_dir: bool) -> String {
    if rel_path.is_empty() {
        return "/".to_owned();
    }
    let mut out = String::with_capacity(rel_path.len() + 2);
    for seg in rel_path.split('/') {
        out.push('/');
        for b in seg.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    if is_dir && !out.ends_with('/') {
        out.push('/');
    }
    out
}

pub(super) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(super) fn parse_range_header(header: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    let (start_s, end_s) = spec.split_once('-')?;
    if start_s.is_empty() {
        let suffix = end_s.trim().parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start = start_s.trim().parse::<u64>().ok()?;
    if start >= total {
        return None;
    }
    let end =
        if end_s.trim().is_empty() { total - 1 } else { end_s.trim().parse::<u64>().ok()?.min(total - 1) };
    if start > end {
        return None;
    }
    Some((start, end))
}

fn unix_ms_to_utc_parts(unix_ms: i64) -> (i64, u32, u32, u32, u32, u32, u32) {
    let secs = unix_ms.max(0) / 1000;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    // 1970-01-01 was a Thursday (index 4 where 0 = Sun).
    let wday = ((days + 4).rem_euclid(7)) as u32;

    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    (year, month, day, hour, min, sec, wday)
}

pub(super) fn format_rfc1123(unix_ms: i64) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (year, month, day, hour, min, sec, wday) = unix_ms_to_utc_parts(unix_ms);
    let d_name = DAYS[wday as usize];
    let m_name = MONTHS[(month - 1) as usize];
    format!("{d_name}, {day:02} {m_name} {year:04} {hour:02}:{min:02}:{sec:02} GMT")
}

pub(super) fn format_iso8601(unix_ms: i64) -> String {
    let (year, month, day, hour, min, sec, _) = unix_ms_to_utc_parts(unix_ms);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
}
