# iroh-mdns-address-lookup, patched

This is [iroh-mdns-address-lookup](https://crates.io/crates/iroh-mdns-address-lookup)
0.6.1 by the n0 team (MIT OR Apache-2.0, see `LICENSE-MIT` and
`LICENSE-APACHE`), with five small changes, marked "NectarLink patch" in `src/lib.rs`.

## The changes

1. `MdnsAddressLookupBuilder::multicast_interfaces(include)` makes mDNS send and
   receive on every local IPv4 address that `include` accepts, following the
   endpoint's addresses as they change (swarm-discovery's per-interface sockets).
   `include` is a closure, so it can follow state of its own: on Android it
   accepts the hotspot, tethering, Wi-Fi and Ethernet addresses the app reports.

   Without it, swarm-discovery joins the mDNS group on one interface only, the
   one the OS picks for multicast. On a PC with Hyper-V, WSL or VPN adapters
   ranked above Wi-Fi, that's a virtual adapter, so the PC never hears or
   answers phones on the LAN (thtbee/nectarlink#148). On a phone that shares
   mobile data through its hotspot or USB tethering, it's mobile data, so a
   laptop on that hotspot or cable never finds the phone.

2. `deliver_to_resolvers` prunes closed `resolve()` senders when a `Discovered`
   message arrives and only marks the sighting as explicitly resolved when at
   least one live receiver accepted it. Without this, a dial that timed out
   before `lookup_duration(cadence)` left a dead sender in `senders`, which
   suppressed `DiscoveryEvent::Discovered` for passive subscribers (so the
   reconnect supervisor was never woken even though the peer's address was
   cached).

3. `DiscoveryEvent::Heard` goes to subscribers for every announcement received
   (not expiries), before the cache drops unchanged ones and before a `resolve()`
   takes it. `Discovered` stays as it was. NectarLink uses it to tell a peer that's
   announcing now from one only known from the cache (#1404).

4. Each `resolve()` starts a timer task in a `JoinSet` that was never joined, so
   every finished timer stayed in the set for as long as the service ran. Finished
   ones are now let go before the next is added.

5. `MdnsAddressLookupBuilder::announce_filter(plan)` passes `plan` to the patched
   swarm-discovery (`third_party/swarm-discovery/NECTARLINK.md`), which then makes
   an `Announcement` for each response and announces on each interface only the
   addresses it accepts there, with IPv6 out the interface it names. A PC uses
   it to keep the address of a network it serves, such as its own hotspot, to that
   network (thtbee/nectarlink#1418).

The tests in `src/lib.rs` are upstream's and need its dev-dependencies, so
they aren't built here.

## Dropping it

Upstream is working on the same problem
(n0-computer/iroh-address-lookups#7 and #26). Once a release has it and a way
to announce different addresses per interface, remove this folder and the
`[patch.crates-io]` entry in the workspace `Cargo.toml`, and switch
`install_mdns_locked` in `core/nectarlink-core/src/node.rs` to the upstream
options.
