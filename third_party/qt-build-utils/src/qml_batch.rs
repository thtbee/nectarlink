// SPDX-FileCopyrightText: 2026 The NectarLink contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! NectarLink patch, not in upstream's crate: compiles a module's QML files on
//! all cores, and has the C++ compiler read their code in batches.

use crate::{QmlCacheArguments, QmlCacheProducts, QmlFile, QtToolQmlCacheGen};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
};

/// QML files whose generated C++ is compiled as one file. Each of those starts
/// by reading the same Qt headers, which takes longer than the rest of it. More
/// per batch saves little and leaves less to compile side by side.
const BATCH: usize = 8;

/// Runs qmlcachegen for every file, as many at once as Cargo builds with. The
/// results are in the order of `files`.
pub(crate) fn compile_all(
    tool: &QtToolQmlCacheGen,
    args: &QmlCacheArguments,
    files: &[QmlFile],
) -> Vec<QmlCacheProducts> {
    let jobs = std::env::var("NUM_JOBS")
        .ok()
        .and_then(|jobs| jobs.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, files.len().max(1));
    let next = AtomicUsize::new(0);
    let products: Vec<OnceLock<QmlCacheProducts>> = files.iter().map(|_| OnceLock::new()).collect();
    // A file that doesn't compile panics in its thread, which prints why and
    // then panics here too once the others are done.
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(file) = files.get(index) else { break };
                let _ = products[index].set(tool.compile(args.clone(), file.get_path()));
            });
        }
    });
    products
        .into_iter()
        .map(|product| product.into_inner().expect("every QML file was compiled"))
        .collect()
}

/// Writes files that `#include` the generated ones, [BATCH] each, next to them.
/// qmlcachegen puts each file's code in a namespace of its own, so they don't
/// clash in one translation unit.
pub(crate) fn write_batches(generated: &[PathBuf]) -> Vec<PathBuf> {
    generated
        .chunks(BATCH)
        .enumerate()
        .map(|(index, files)| {
            let dir = files[0].parent().expect("generated files are in a folder");
            let path = dir.join(format!("qmlcache_batch_{index}.cpp"));
            let includes: String = files
                .iter()
                .map(|file| format!("#include \"{}\"\n", file.display().to_string().replace('\\', "/")))
                .collect();
            std::fs::write(&path, includes)
                .unwrap_or_else(|err| panic!("Could not write {}: {err}", path.display()));
            path
        })
        .collect()
}
