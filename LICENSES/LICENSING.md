# Licensing

NectarLink is distributed under several licenses, depending on the part of the
project. The apps are under the GNU General Public License, version 3 or later;
its text is in [LICENSE](../LICENSE). The texts of all the licenses are in
[LICENSES/](./).

| Part of the project | License |
|---|---|
| Desktop app (`desktop/`), Android app (`android/`), CLI (`core/nectarlink-cli/`) | GPL-3.0-or-later, with the additional permission in [LICENSES/APP-STORE-EXCEPTION.md](APP-STORE-EXCEPTION.md) |
| MCP server (`core/nectarlink-mcp/`) | GPL-3.0-or-later |
| Core libraries: `nectarlink-core` (LocalSend is part of it), `nectarlink-protocol`, `nectarlink-adb`, `nectarlink-ffi`, `nectarlink-actions`, `nectarlink-feed-signature` | MPL-2.0 |
| Protocol specification and documentation (`docs/`) | CC-BY-4.0 |
| Other projects' code (`third_party/`) | Its own license, in its folder: `iroh` (parts from Tailscale, BSD-3-Clause), `iroh-mdns-address-lookup`, `netwatch` and `qt-build-utils` are MIT OR Apache-2.0, `swarm-discovery` is Apache-2.0, `directshow-baseclasses` is MIT |
| Fonts (`assets/fonts/`) | OFL-1.1, next to each font |
| Icon font (`assets/icons/`, `third_party/material-symbols/`) | Apache-2.0 |
| Player icons (`assets/player-icons/`) | CC0-1.0, from Simple Icons, except as its README says; the marks belong to their owners |
| libopus (`third_party/libopus/`) | BSD-3-Clause |
| Anything not listed above | GPL-3.0-or-later, with the additional permission in [LICENSES/APP-STORE-EXCEPTION.md](APP-STORE-EXCEPTION.md) |

Individual source files may state their license with an SPDX header, for
example:

```
// SPDX-License-Identifier: MPL-2.0
```

When a file's header and this table disagree, the file's header applies.

The NectarLink name and logo are not licensed under any of the licenses above.
See [TRADEMARKS.md](TRADEMARKS.md).

Copyright (C) 2026 The NectarLink contributors.
