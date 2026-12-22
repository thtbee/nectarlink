# ADR 0011: Windows 10, Linux, macOS and the app stores

- **Status:** Accepted
- **Date:** 2026-12-22
- **Replaces:** [ADR 0008](0008-platforms-and-distribution.md)

## Context

ADR 0008 kept to Windows 11 and Android, sent out through GitHub. Since then
people asked for the other desktops, and the shared Rust core and Qt Quick made
each one a port, not a second app. This records what ships now.

## Decision

- **Windows** 10 (version 2004) and 11 on x64, and 11 on ARM64. What needs
  Windows 11 (Mica, the Media Foundation virtual camera) has a Windows 10
  counterpart or is left out there.
- **Linux** with glibc 2.39 or newer, x86_64 and ARM64: `.deb`, `.rpm`, AppImage,
  a tarball with an install script, and Nix.
- **macOS** 14.4 or newer, as a preview, in one app for Apple silicon and Intel.
- **Android** 8 and later in three builds: GitHub, Google Play and F-Droid. The
  Play build leaves out what its policies don't allow.
- **GitHub Releases** stays the main source, with a signed feed for Stable and
  Nightly.

## Consequences

- OS code sits behind one interface (`desktop/app/src/win`, `linux`, `mac`), and a
  feature a system can't have is hidden or says why.
- CI builds and checks every platform.
- [The three Android builds](../technical/app-stores.md) says what each build
  leaves out and how that's checked.
