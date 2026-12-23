# Contributing to NectarLink

Thank you for helping with NectarLink. The project is young, so the codebase
and these guidelines still change often.

## Before you start

- Read [docs/technical/architecture.md](../docs/technical/architecture.md),
  [docs/technical/security-model.md](../docs/technical/security-model.md),
  [docs/technical/protocol-overview.md](../docs/technical/protocol-overview.md), and
  [docs/technical/building-and-testing.md](../docs/technical/building-and-testing.md)
  to understand how NectarLink works today. See [docs/PLAN.md](../docs/PLAN.md)
  for the original plan from October 2026.
- For anything bigger than a small fix, open an issue first so we can agree on
  the approach.
- Be kind. Everyone is expected to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Sign your commits (DCO)

NectarLink uses the [Developer Certificate of Origin](../LICENSES/DCO.txt) instead of a
CLA. By signing off, you certify that you wrote the change or otherwise have
the right to submit it under the project's licenses.

Add a sign-off line to every commit:

```
git commit -s -m "Your message"
```

This appends a line like:

```
Signed-off-by: Your Name <you@example.com>
```

Commits without a sign-off can't be merged, and a check on every pull request
looks for it. If you forgot, this adds it to every commit on your branch:

```
git rebase --signoff origin/main
git push --force-with-lease
```

## Licensing of contributions

Your contribution is licensed under the license that covers the files you
change, as described in the top-level [LICENSING.md](../LICENSES/LICENSING.md) file. For GPL-licensed
parts, this includes the [app-store exception](../LICENSES/APP-STORE-EXCEPTION.md).

## Building and checking

The [README](../README.md#building-from-source) lists the requirements and build commands.
Before opening a pull request, run the same checks as CI:

```powershell
./scripts/check.ps1
```

Without Qt, `./scripts/check.ps1 -Core` runs what CI's Core job runs (add
`-Fast` to skip its tests).

A pull request that changes only docs (Markdown, `docs/` apart from
`docs/design/`, `LICENSES/`) skips CI's builds; the rule is in
`.github/scripts/docs-only.sh`. The core's tests read `CHANGELOG.md` and
`docs/CHANGELOG.zh-CN.md`, so a change to either still runs them. Other pull requests
build the parts of the project they touch (only the Android app for a change in
`android/`, for example), and changes to `Cargo.toml`, `Cargo.lock` or the CI workflow build
everything; the rules are in `.github/scripts/ci_surfaces.py`. main always
builds everything. To see what a branch's pull request would build, run CI
by hand on the branch with `pr_scope` ticked.

The desktop app's shared QML components have tests in
`desktop/app/tests/qml` (`tst_*.qml`, Qt Quick Test), which check.ps1 runs
through `./scripts/qml-tests.ps1`. The Rust singletons the components read
are stubbed in `desktop/app/tests/qml/stubs`; a test that needs one more
adds it there.

## Changelog entries

Start an entry in `CHANGELOG.md` with its point in bold: What's new in both
apps shows only that line. In Simplified Chinese it shows the line's
translation from `docs/CHANGELOG.zh-CN.md`, looked up by the English. You don't have
to write it: a line that's new or reworded shows in English until it has one,
and CI only warns. To add it, run
`python .github/scripts/whats_new_zh.py --update`, which lists the lines that
are missing, and write the Chinese under yours. If you reword an entry that has
its Chinese, the same command puts that under **Unused**, to move back under
the new line.

## Following code that moved

Big files get split up from time to time. A split moves code without changing
it, as a commit of its own, and `scripts/move-check.py` proves that: it fails
on any line that isn't moved, apart from the `mod`, `use` and `import` lines a
move needs. Those commits are listed in `.git-blame-ignore-revs`.

To see who last really changed a line, skip them:

```sh
git config blame.ignoreRevsFile .git-blame-ignore-revs   # once per clone
git blame -C -C -M path/to/file.rs
```

`-M` follows lines moved inside a file, and `-C -C` follows lines that came
from another file in the same commit. GitHub's blame view skips the listed
commits on its own.

## Ground rules for code

These come from the plan and will grow into a full style guide:

- **Rust is the source of truth.** Business logic lives in Rust. QML only
  describes screens, layout and animation.
- **One bridge.** Only `desktop/app/src/bridge` (cxx-qt) connects Rust to Qt.
- **Privacy first.** Never log notification text, message content, file names
  or keys. The [daily count](../core/nectarlink-core/src/diag/usage.rs) sends
  version, channel, platform, OS version, phone make and model on Android,
  yesterday's feature outcome counts and a random 128-bit ID only for counting
  installs. It defaults on for PC and the GitHub build and off for F-Droid;
  the Google Play build asks once and stays off without a yes.
  Debug builds skip it. Android waits a day before the first count.
  Turning it off in Settings > Storage and privacy deletes the ID. Turning it
  back on creates a new one. PCs also honor `NECTARLINK_NO_DAILY_COUNT=1`.
- **All user-facing strings are translatable**: `qsTr` in QML,
  `tr!("Context", "Sent to %1", name)` for text the desktop app builds in
  Rust, string resources on Android. After changing text on Windows, run
  `cargo xtask strings`, then `lupdate` over every catalogue and the
  template, as [docs/translating.md](../docs/translating.md) shows. That page
  also covers translating NectarLink into a new language.
- **Accessibility is not optional.** Labels for screen readers and full
  keyboard navigation from day one.
- Format with `cargo fmt` and keep `cargo clippy` clean. Android code follows
  the official Kotlin style.

## Questions and ideas

Questions, ideas that need talking through, and "how do I…" belong in
[Discussions](https://github.com/thtbee/nectarlink/discussions), not issues.
For a quick chat with other contributors, join the [Hive on Discord](https://nectarlink.org/discord).

## Reporting bugs

Open an issue with your Windows build, phone model, Android version, and the
NectarLink versions on both sides. To catch the PC's and the phone's logs
while you make the bug happen, run `./scripts/capture-repro.ps1` (it needs
adb for the phone's), and read what it saved before you attach it. Security problems go through
[SECURITY.md](SECURITY.md) instead, never a public issue.
