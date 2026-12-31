# Contributing

This guide summarizes the repository conventions, module header requirements, protocol change rules, and pre-submission checks for contributing to NectarLink. See also the root [`CONTRIBUTING.md`](../../.github/CONTRIBUTING.md) and [`LICENSING.md`](../../LICENSES/LICENSING.md).

## License

NectarLink uses three licenses across the repository (see [`LICENSING.md`](../../LICENSES/LICENSING.md)):
- **Core libraries** (`nectarlink-protocol`, `nectarlink-core`, `nectarlink-ffi`, `nectarlink-adb`, `nectarlink-actions` and `nectarlink-feed-signature` in `core/`): [`MPL-2.0`](../../LICENSES/MPL-2.0.txt)
- **Applications and CLI** (`desktop/`, `android/`, `core/nectarlink-cli`, `core/nectarlink-mcp`): [`GPL-3.0-or-later`](../../LICENSES/GPL-3.0-or-later.txt) with an [`app-store exception`](../../LICENSES/APP-STORE-EXCEPTION.md)
- **Protocol specification and documentation** (`docs/`): [`CC BY 4.0`](../../LICENSES/CC-BY-4.0.txt)

Contributions are accepted under the [`Developer Certificate of Origin`](../../LICENSES/DCO.txt).

## SPDX Header Policy

Every Rust (`.rs`), Kotlin (`.kt`), C++ (`.cpp`, `.h`), and QML (`.qml`) source file must start with the appropriate `SPDX-License-Identifier` comment:

```rust
// SPDX-License-Identifier: MPL-2.0
```

or for application, CLI and MCP server files:

```rust
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
```

The second line goes in every GPL file, right under the first, except generated ones.

- Verified automatically by [`scripts/check-headers.ps1`](../../scripts/check-headers.ps1) and [`scripts/check.ps1`](../../scripts/check.ps1).
- Never log message text, phone numbers, contact names, file paths, or clipboard contents (see [`docs/protocol/v0.md`](../protocol/v0.md) section 11).

## Code Style and Static Analysis

### Rust

- **Formatting**: Format all Rust code with `cargo fmt --all`. Configuration lives in [`rustfmt.toml`](../../rustfmt.toml).
- **Lints**: Workspace-wide lints are configured in the root [`Cargo.toml`](../../Cargo.toml) (`unsafe_op_in_unsafe_fn = "warn"`, `dbg_macro = "warn"`, `todo = "warn"`). All code must pass `cargo clippy --workspace --all-targets -- -D warnings` with zero warnings.
- **Error Handling**:
  - Use typed `thiserror` enums (`CoreError`, `FrameError`, `PairError`) across `nectarlink-protocol` and `nectarlink-core` public APIs.
  - Never unwrap fallible network, CBOR, file I/O, or SQLite operations on untrusted peer inputs.
- **`unsafe` Blocks**:
  - Avoid `unsafe` in `nectarlink-protocol` and `nectarlink-core`.
  - Where Win32/COM/FFI calls require `unsafe` (such as `DpapiKeyProtector`, `desktop/vcam` COM interfaces, or `desktop/app` Win32/WASAPI/DXGI interop), keep the `unsafe` block minimal and document the pointer/lifetime invariants.

### Kotlin (Android)

- Follow standard Kotlin conventions (`kotlin.code.style=official` in `android/gradle.properties`).
- Run blocking disk, SQLite, or FFI calls on `Dispatchers.IO`, never on the main UI thread.
- Keep `Compose` list items free of per-frame allocations (such as `SimpleDateFormat` creation inside `LazyColumn` item blocks) to preserve the `< 5%` scroll jank budget.

### QML (Desktop)

- Read colors, spacing, radii, and typography exclusively from the `Theme` singleton (`desktop/app/qml/Theme.qml`, built on the generated `Tokens.qml`) rather than hardcoding hex literals.
- Gate continuous animations (`NumberAnimation`, `RotationAnimator`) on item visibility and active window state so minimized tray mode consumes `0.00%` CPU.

## Adding or Modifying a Capability

When introducing a new cross-device capability or extending an existing wire message:

1. **Specification First (`docs/protocol/`)**: Document the capability ID, stream framing, CBOR message schemas, and error handling in [`docs/protocol/`](../protocol/v0.md) and register the capability in [`docs/protocol/capabilities.md`](../protocol/capabilities.md).
2. **The Capability List (`docs/protocol/capabilities.json`)**:
   - Add the ID to [`docs/protocol/capabilities.json`](../protocol/capabilities.json), the one list of capability IDs, with which kinds of device send it (`sent_by`), which features need it (`needed_by`) and the Android permission it comes with, if any. Keep the IDs sorted.
   - Run `cargo xtask capabilities` to write its constants into `core/nectarlink-protocol/src/capabilities.rs` and the Android app's `CapabilityIds.kt`; don't edit either by hand. It also holds the list against the IDs each app is pinned to announce, so add the ID to the pinned lists of the apps that send it (`core/nectarlink-core/src/features/tests.rs`, `desktop/app/src/core_host.rs`, `CapabilityListPinTest.kt`, `core/nectarlink-cli/src/daemon/mod.rs`). CI runs `cargo xtask capabilities --check`, which fails when the generated files are out of date (see [The capability list](architecture.md#the-capability-list)).
3. **Protocol Types (`core/nectarlink-protocol`)**:
   - Add the capability's name next to its message types in the service's file in `src/messages/` (`file_bodies.rs`, `sms_bodies.rs` and so on; a new service gets its own `<name>_bodies.rs`, declared and re-exported in `src/messages/mod.rs`), as the other services do.
   - Define the serde-serializable structs in that file using `#[serde(default)]` / `#[serde(skip_serializing_if = "Option::is_none")]` so wire changes remain backward-compatible.
4. **Authorization Mapping (`core/nectarlink-core/src/features/`)**:
   - Add the feature to `FEATURES` in `features/registry.rs`, naming the capability through its constant (`cap::...`), and gate it on an existing or new toggle in `DEVICE_TOGGLES` (`features/mod.rs`; `Shared::toggle_on` in the handler).
   - Decide whether the toggle is on by default or a high-sensitivity opt-in (its default in `DEVICE_TOGGLES`), and whether the feature must be restricted over `ConnectionPath::Relay` (**Connect over mobile data** / `away_mode`).
5. **Core & FFI Plumbing (`core/nectarlink-core`, `core/nectarlink-ffi`)**:
   - Implement the handler in `nectarlink-core` and check the device's toggle (`Shared::toggle_on`) on both inbound and outbound paths.
   - If Android needs the API, expose it on `NectarlinkNode` in `core/nectarlink-ffi/src/node/` (the file for its area, records in `src/records/`) and run `android\gradlew.bat generateUniffiBindings` (or `cargo run -p nectarlink-ffi --bin uniffi-bindgen`).
6. **Two-Device Integration Test (`core/nectarlink-core/tests/two_devices/`)**:
   - Add an end-to-end test, in the area's file (`files.rs`, `clipboard.rs` and so on; the shared setup is in `harness.rs`), spinning up two in-process `Node` instances over QUIC to verify capability negotiation, happy-path execution, and toggle denial behavior.

## Database Migrations (`core/nectarlink-core/src/store/`)

If a change alters the SQLite schema:

1. Append a migration to `MIGRATIONS` in `core/nectarlink-core/src/store/schema.rs` (using `ALTER TABLE` or `CREATE TABLE IF NOT EXISTS`) so existing user databases upgrade without data loss. Its place in the list is the new schema version (`PRAGMA user_version`); never change one that has shipped.
2. Can the version before still use the database, because the migration only adds tables, or columns with a default? Then add its number to `ONLY_ADDS`, so going back loses nothing. When in doubt, leave it out: the version before then goes back to its copy.
3. Keep the names of `peers`, `peer_toggles`, `unlock_vault`, `send_queue`, `cancelled_transfers`, `finished_transfers`, `meta` and `timeline`, and of the columns `keep_from_attached` (`store/copies.rs`) reads. An older version that goes back to its copy reads them in the newer database, to keep unpaired devices out and withdrawn permissions off. If it can't, every device is left without permissions until the user turns them on again.
4. Add a test in `store/tests/schema.rs` verifying both fresh database creation and migration from the previous version.
5. List the new version in [`storage-and-retention.md`](storage-and-retention.md).

A state file beside the database whose format changes so that the version before can't read it gets a new name, and the old one stays there for 30 days. Fields that are only added need neither.

## Pre-Submission Checklist

Before opening a pull request or merging a change, run the full verification script from the repository root:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check.ps1
```

Verify that:
- `cargo fmt --all -- --check` produces no diff.
- `cargo clippy --workspace --all-targets -- -D warnings` exits cleanly.
- `cargo test --workspace` passes all unit and integration tests.
- `scripts/check-headers.ps1` reports `OK`.
- `cargo xtask tokens --check` confirms generated design token files are in sync.
- `cargo xtask capabilities --check` confirms the capability constants match `docs/protocol/capabilities.json` and the apps' pinned lists.
- `android/gradlew.bat compileGithubDebugKotlin` succeeds when Android or FFI code is touched.
