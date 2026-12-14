# swarm-discovery, patched

This is [swarm-discovery](https://crates.io/crates/swarm-discovery) 0.6.6 by Roland
Kuhn (Apache-2.0, see `LICENSE.Apache_2.0`), with one change, marked "NectarLink
patch" in `src/`.

## The change

`Discoverer::with_announce_filter(filter)` calls `filter` once for each response
for an `Announcement`, and builds the response for each IPv4 interface socket on
its own, with only the addresses the announcement's `keep` accepts on that
interface, and one for the main sockets (IPv6, and IPv4 without interface
sockets). An interface left with no address gets no response. IPv6 multicast goes
out the interface the announcement names (`IPV6_MULTICAST_IF`), or the OS's pick;
if the socket won't take it, nothing goes out on IPv6 that round. Without a
filter, nothing changes: one response with every address goes out everywhere, as
upstream.

NectarLink uses it so a PC keeps the address of a network it serves, such as its
own hotspot, to that network (thtbee/nectarlink#1418). Upstream sends the same
response on every interface, so a phone on the PC's Wi-Fi is told the PC's hotspot
address too, and a phone on that hotspot the Wi-Fi one. With Windows' connection
sharing on, those addresses lead across the PC's own forwarding instead of the
link the phone is on.

The send paths in `src/socket.rs` are split into helpers so the per-interface send
shares them; what each sends is unchanged. The workspace's CI leaves `third_party`
out, so the tests in `src/` don't run there; `cargo test --lib --manifest-path
third_party/swarm-discovery/Cargo.toml` runs them (the doc tests need upstream's
dev-dependencies).

## Dropping it

Once upstream can announce different addresses per interface, remove this folder
and its `[patch.crates-io]` entry in the workspace `Cargo.toml` (and its inputs in
`android/app/build.gradle.kts`), and move `MdnsAddressLookupBuilder::announce_filter`
in `third_party/iroh-mdns-address-lookup` to the upstream option.
