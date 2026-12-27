# qt-build-utils, patched

This is [qt-build-utils](https://crates.io/crates/qt-build-utils) 0.10.0 by
KDAB, part of [CXX-Qt](https://github.com/KDAB/cxx-qt) (MIT OR Apache-2.0, see
`LICENSE-MIT` and `LICENSE-APACHE`), with one change to how it compiles QML
files and a small one to the order of Qt's modules. `cxx-qt-build` runs it from
`desktop/app/build.rs`. It's a build tool: nothing of it is in the app.

## The changes

In `src/qml_batch.rs`, called from `register_qml_module` in `src/lib.rs` (marked
"NectarLink patch"):

1. `qmlcachegen` turns each QML file into C++. Upstream runs it for one file
   after another; here as many run at once as Cargo builds with (`NUM_JOBS`).
2. Upstream has every generated C++ file compiled alone. Each one starts by
   reading the same Qt headers, about 21 of them, which is most of its time.
   Here small files `#include` eight generated ones each, and those are compiled
   instead. `qmlcachegen` puts each file's code in its own namespace, so nothing
   clashes.

Measured with 24 of the app's files on one core (MSVC): 30.8 s one by one, 6.6 s
in batches of eight. The app has about 280.

In `QtBuild::with_installation` in `src/lib.rs`, also marked:

3. The Qt modules are sorted. `cxx-qt-build` keeps them in a `HashSet`, so each
   build had its include folders in another order, and a compiler cache (CI's
   sccache) saw another command every time.

`rustfmt.toml` keeps our formatting off upstream's code, so a diff with the crate
from crates.io shows only the change. The crate's `Cargo.toml` leaves out
upstream's lints and packaging switches.

## For upstream

The parts are general and could go to KDAB/cxx-qt as they are:

- Problem: a module with many QML files spends most of its build in
  `qmlcachegen`, one file at a time, and in reading the Qt headers again for
  each generated file.
- Change: `QtToolQmlCacheGen::compile` only needs `&self` and writes one file
  named after its input, so it can run on several threads. `QmlModuleRegistrationFiles::qmlcachegen`
  then lists the batch files instead of the generated ones; `cxx-qt-build` adds
  them to its `cc::Build` as before.
- The order of the modules is better settled in `cxx-qt-build`, with a `BTreeSet`.
- To settle there: whether the batch size is a builder option (CMake's own unity
  builds default to 8), and whether to use Cargo's jobserver instead of `NUM_JOBS`.

Not proposed to them yet.

## Dropping it

Once a release of `cxx-qt-build` does this, or the app moves to another version
of it, remove this folder and its `[patch.crates-io]` entry in the workspace
`Cargo.toml`. A new version needs the patch made again on that version's
`qt-build-utils`: Cargo ignores a patch whose version doesn't fit, with a warning.
