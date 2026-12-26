# Licenses of the app's libraries

What Settings › Help and about › Licenses can't read from the libraries themselves.

The Android build lists every library on each build's classpath with its version,
the license its POM names and the license files it ships (`BundleNotices` in
[`app/build.gradle.kts`](../app/build.gradle.kts)). A license it doesn't know, or one
whose text has to name the copyright holders and doesn't come with the library, stops
the build. It then belongs in `libraries.json`:

- `licenses`: a license's name as POMs write it, and its SPDX identifier.
- `libraries`: a library (`group:name`, or `group:*` for all of a group) whose POM isn't
  enough. `pom` is what the POM says now, so a library that changes its license stops the
  build again; `license` is what it's under, and `texts` are the files to show beside those
  it ships: from this folder, or from the repository's `LICENSES/`.

The texts here are the projects' own, taken from their repositories.
