# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import contextlib
import importlib.util
import io
import tempfile
import unittest
import zipfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[2] / "scripts"


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), SCRIPTS / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


flags = load("build-paths")
check = load("check-build-paths")


class Variables(unittest.TestCase):
    def test_linux_rewrites_rust_and_c(self):
        out = flags.variables(
            "/home/runner/work/nectarlink/nectarlink", "/home/runner/.cargo", "/home/runner/.rustup/t",
            "abc", False, {"CFLAGS": "-O1"},
        )
        self.assertNotIn("CARGO_HOME", out)
        self.assertEqual(
            out["RUSTFLAGS"].split(),
            [
                "--remap-path-prefix=/home/runner/.cargo=/.cargo",
                "--remap-path-prefix=/home/runner/work/nectarlink/nectarlink=/nectarlink-src",
                "--remap-path-prefix=/home/runner/.rustup/t/lib/rustlib/src/rust=/rustc/abc",
            ],
        )
        self.assertEqual(out["CFLAGS"].split()[0], "-O1", "what was set stays")
        self.assertIn("-ffile-prefix-map=/home/runner/.cargo=/.cargo", out["CXXFLAGS"].split())

    def test_qts_headers_name_no_folder_either(self):
        qt = "/home/runner/work/nectarlink/Qt"
        args = ("/home/runner/work/nectarlink/nectarlink", "/home/runner/.cargo", "/home/runner/.rustup/t", "abc")
        out = flags.variables(*args, False, {}, qt)
        self.assertIn(f"-ffile-prefix-map={qt}=/qt", out["CXXFLAGS"].split())
        self.assertNotIn("CXXFLAGS", flags.variables(*args, True, {}, qt))

    def test_windows_moves_cargo_out_of_the_users_folder(self):
        out = flags.variables(
            r"D:\a\nectarlink\nectarlink", r"C:\Users\runneradmin\.cargo", r"C:\Users\runneradmin\.rustup\t",
            "abc", True, {},
        )
        self.assertEqual(out["CARGO_HOME"], r"D:\cargo")
        self.assertIn(r"--remap-path-prefix=D:\cargo=/.cargo", out["RUSTFLAGS"].split())
        self.assertNotIn("CFLAGS", out, "MSVC doesn't take them")

    def test_a_folder_that_would_be_split_is_refused(self):
        with self.assertRaises(SystemExit):
            flags.variables("/home/a b/x", "/c", "/s", "abc", False, {})


class Check(unittest.TestCase):
    def test_it_finds_the_build_machine_in_plain_and_wide_text(self):
        for path in (
            r"C:\Users\runneradmin\.cargo\registry\src\i\iroh-1.3.0\src\lib.rs",
            r"C:\Users\RUNNER~1\CARGO~1\registry\src\x.c",
            "/home/runner/work/nectarlink/nectarlink/x.rs",
            "/Users/runner/.cargo/registry/src/i/x.rs",
        ):
            self.assertEqual(check.paths_in(b"\0\1" + path.encode() + b"\0"), [path])
        wide = r"C:\Users\runneradmin\x.c"
        self.assertEqual(check.paths_in(b"\0\0" + wide.encode("utf-16-le") + b"\0\0"), [wide])

    def test_what_replaces_them_is_fine(self):
        for path in (
            r"/.cargo\registry\src\i\iroh-1.3.0\src\lib.rs", r"D:\cargo\registry\src\i\x.c",
            "/rustc/abc/library/core/src/option.rs", "/nectarlink-src/core/x.rs", "/home/runners/x",
        ):
            self.assertEqual(check.paths_in(path.encode()), [])

    def test_an_app_is_looked_through_library_by_library(self):
        with tempfile.TemporaryDirectory() as folder:
            apk = str(Path(folder) / "app.apk")
            with zipfile.ZipFile(apk, "w", zipfile.ZIP_DEFLATED) as out:
                out.writestr("lib/arm64-v8a/libclean.so", b"/.cargo/registry/src/i/x.rs")
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as said:
                self.assertEqual(check.main([apk]), 0)
                with zipfile.ZipFile(apk, "a", zipfile.ZIP_DEFLATED) as out:
                    out.writestr("lib/arm64-v8a/libleaks.so", b"/home/runner/.cargo/registry/src/i/x.rs")
                self.assertEqual(check.main([apk]), 1)
            self.assertIn("libleaks.so", said.getvalue())

    def test_an_app_without_libraries_isnt_a_pass(self):
        with tempfile.TemporaryDirectory() as folder:
            apk = str(Path(folder) / "app.apk")
            zipfile.ZipFile(apk, "w").close()
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(check.main([apk]), 1)


if __name__ == "__main__":
    unittest.main()
