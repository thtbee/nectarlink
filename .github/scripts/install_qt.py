# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Runs aqtinstall from its source tree, and accepts only files that match
the SHA-256 download.qt.io gives for them.

    python install_qt.py install-qt <host> desktop <version> <arch> --outputdir <dir>

Called by .github/actions/install-qt with aqtinstall's source and its packages
on PYTHONPATH. Any aqt command works; its arguments are passed on.

aqtinstall fetches Qt from download.qt.io, which sends each download to a
mirror, and checks it against a checksum. By itself it also:

- goes on without a check, with a warning, when the checksum of the package
  list (Updates.xml) can't be read;
- follows a redirect when it asks for a checksum, so a mirror could answer;
- can be told by an option or a settings file to skip the checks.

Here each of those stops the install.
"""

import os
import sys
import types

CHECKSUMS_FROM = "https://download.qt.io/"


class Unchecked(RuntimeError):
    """Something would have been used without a checksum."""


def require_checksums(helper, archives, metadata, installer):
    """Replaces the places in aqt's modules where an unchecked file could pass."""
    requests, get_text, get_file = helper.requests, helper.getUrl, helper.downloadBinaryFile

    # In helper only get_hash calls getUrl; the others have their own name for it.
    def checksum(url, timeout, expected_hash=None):
        if not url.startswith(CHECKSUMS_FROM):
            raise Unchecked(f"a checksum has to come from {CHECKSUMS_FROM}, not {url}")
        try:
            answer = requests.get(url, timeout=timeout, allow_redirects=False)
        except requests.exceptions.RequestException as err:
            raise helper.ArchiveConnectionError(f"Failure to connect to {url}: {type(err).__name__}") from err
        if answer.status_code != 200:
            raise helper.ArchiveDownloadError(f"No checksum at {url}: status {answer.status_code}")
        return answer.text

    def checked_text(url, timeout, expected_hash=None):
        if not expected_hash:
            raise Unchecked(f"no checksum for {url}")
        return get_text(url, timeout, expected_hash)

    def checked_file(url, out, hash_algo, exp, timeout):
        if not exp or hash_algo != "sha256":
            raise Unchecked(f"no SHA-256 for {url}")
        return get_file(url, out, hash_algo, exp, timeout)

    helper.getUrl = checksum
    archives.getUrl = metadata.getUrl = checked_text
    installer.downloadBinaryFile = checked_file


def check_settings(settings):
    if settings.ignore_hash or settings.hash_algorithm != "sha256":
        raise Unchecked("aqt's settings turn its checksums off")


def prepare():
    # aqt/version.py is written when aqtinstall is packaged, which it isn't here.
    version = types.ModuleType("aqt.version")
    version.__version__ = "from source"
    sys.modules["aqt.version"] = version
    # Only aqt's own settings.ini, from the pinned source.
    os.environ.pop("AQT_CONFIG", None)
    from aqt import archives, helper, installer, metadata

    check_settings(helper.Settings)
    require_checksums(helper, archives, metadata, installer)


def main():
    if any(arg.startswith(("--UNSAFE", "-c", "--config")) for arg in sys.argv[1:]):
        raise SystemExit("install_qt.py: options that change aqt's settings aren't allowed")
    import aqt

    return aqt.main()


# aqt downloads in processes of its own, which run this file as __mp_main__
# first, so the checks apply there too.
if __name__ in ("__main__", "__mp_main__"):
    prepare()
if __name__ == "__main__":
    sys.exit(main())
