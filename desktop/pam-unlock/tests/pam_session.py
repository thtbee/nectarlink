#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Run as root in a disposable Linux-PAM container with Python 3 and OpenSSL.

    python3 pam_session.py /absolute/path/to/libpam_nectarlink_phone_unlock.so
"""

import contextlib
import ctypes as c
import json
import os
from pathlib import Path
import pwd
import signal
import socket
import subprocess as sp
import sys
import tempfile
import time

SERVICE = "nectarlink-phone-lock"
SOCKET = "nectarlink-phone-unlock.sock"
ACCOUNT = pwd.getpwnam("nobody")
USER = dict(user=ACCOUNT.pw_uid, group=ACCOUNT.pw_gid, extra_groups=[])
SCRIPT = [sys.executable, str(Path(__file__).resolve())]
PAM_AUTH_ERR = 7
PAM_PERM_DENIED = 6
PAM_AUTHINFO_UNAVAIL = 9


def authenticate(confdir, service, account, remote, account_only=False):
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)  # Like a screen locker that leaves it at the default.
    pam = c.CDLL("libpam.so.0")
    handler = c.c_void_p()
    callback_type = c.CFUNCTYPE(c.c_int, c.c_int, c.c_void_p, c.c_void_p, c.c_void_p)

    @callback_type
    def fail_conversation(*_args):
        return 19  # PAM_CONV_ERR

    class Conversation(c.Structure):
        _fields_ = [("callback", callback_type), ("data", c.c_void_p)]

    conversation = Conversation(fail_conversation, None)
    result = pam.pam_start_confdir(
        service.encode(), account.encode(), c.byref(conversation), os.fsencode(confdir), c.byref(handler)
    )
    assert result == 0, f"pam_start_confdir returned {result}"
    if remote:
        assert pam.pam_set_item(handler, 4, remote.encode()) == 0  # PAM_RHOST
    if account_only:
        result = pam.pam_acct_mgmt(handler, 0)
    else:
        result = pam.pam_authenticate(handler, 0)
        if result == 0:
            assert pam.pam_setcred(handler, 2) == 0  # PAM_ESTABLISH_CRED
            assert pam.pam_acct_mgmt(handler, 0) == 0
    assert pam.pam_end(handler, result) == 0
    print(result)


def read_frame(stream):
    with stream.makefile("rb") as reader:
        header = reader.read(4)
        if not header:
            return None
        assert len(header) == 4
        length = int.from_bytes(header, "big")
        assert 0 < length <= 2048
        body = reader.read(length)
        assert len(body) == length
        return body


def taps(path, count):
    """A NectarLink whose phone starts `count` attempts on the line a lock screen holds."""
    event = lambda name: json.dumps(dict(version=2, event=name)).encode() + b"\n"
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(path)
        os.chmod(path, 0o600)
        listener.listen()
        listener.settimeout(8)
        print("ready", flush=True)
        line, _ = listener.accept()
        with line:
            line.settimeout(8)
            print(read_frame(line).decode(), flush=True)
            line.sendall(event("waiting"))
            for _ in range(int(count)):
                line.sendall(event("start"))
                stream, _ = listener.accept()
                with stream:
                    stream.settimeout(8)
                    print(read_frame(stream).decode(), flush=True)
                    stream.sendall(bytes.fromhex(sys.stdin.readline().strip()))
                    stream.shutdown(socket.SHUT_WR)
            sys.stdin.readline()  # Until the test has what it wants, then NectarLink quits.


def relay(path, attempts):
    with socket.socket(socket.AF_UNIX) as listener, contextlib.ExitStack() as connections:
        listener.bind(path)
        os.chmod(path, 0o600)
        listener.listen()
        listener.settimeout(8)
        print("ready", flush=True)
        requests = []
        for _ in range(int(attempts)):
            stream, _ = listener.accept()
            connections.enter_context(stream)
            stream.settimeout(8)
            requests.append((stream, read_frame(stream)))
        print(json.dumps([json.loads(body) if body else None for _, body in requests]), flush=True)
        for stream, body in requests:
            if not body:
                continue
            response = sys.stdin.readline().strip()
            if response:
                stream.sendall(bytes.fromhex(response))
            stream.shutdown(socket.SHUT_WR)


def hangs(path, _attempts):
    """A NectarLink that doesn't run any more, though the system still takes its connections."""
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(path)
        os.chmod(path, 0o600)
        listener.listen()
        print("ready", flush=True)
        time.sleep(8)


def hangup(path, _attempts):
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(path)
        os.chmod(path, 0o600)
        listener.listen()
        listener.settimeout(8)
        print("ready", flush=True)
        listener.accept()[0].close()  # Like a busy or quitting relay.


def exercise(module):
    assert os.geteuid() == 0
    assert module.is_file()
    with tempfile.TemporaryDirectory(dir="/run", prefix="nectarlink-pam-test-") as directory:
        root = Path(directory)
        root.chmod(0o755)
        runtime = root / "runtime"
        runtime.mkdir(mode=0o700)
        os.chown(runtime, ACCOUNT.pw_uid, ACCOUNT.pw_gid)
        store = root / "store"
        store.mkdir(mode=0o755)
        conf = root / "pam.d"
        conf.mkdir(mode=0o755)
        test_key = root / "phone.key"
        sp.run(["openssl", "ecparam", "-name", "prime256v1", "-genkey", "-noout", "-out", test_key], check=True)
        point = sp.check_output(["openssl", "pkey", "-in", test_key, "-pubout", "-outform", "DER"])[-65:]
        assert point[0] == 4  # The final bytes of this SPKI are the uncompressed EC point.
        enrollment = dict(pc=[1] * 32, phone=[2] * 32, uid=ACCOUNT.pw_uid, public_key=list(point))
        record = store / f"{ACCOUNT.pw_uid}.json"
        record.write_text(json.dumps(enrollment))
        record.chmod(0o644)
        stack = (
            f"auth required {module} enrollment_dir={store} runtime_dir={runtime}\n"
            f"account required {module}\n"
        )
        (conf / SERVICE).write_text(stack)
        (conf / "wrong-service").write_text(stack)
        # KDE's lock screen runs kde-fingerprint beside the password; an admin opts it in.
        (conf / "kde-fingerprint").write_text(
            f"auth required {module} enrollment_dir={store} runtime_dir={runtime} allow_service=kde-fingerprint\n"
            f"account required {module} allow_service=kde-fingerprint\n"
        )
        # One waits for a phone that's asleep, the other for the phone to start it.
        for name, options in [("waits-asleep", "wait_asleep=yes"), ("from-phone", "start=phone wait_asleep=yes")]:
            (conf / name).write_text(
                f"auth required {module} enrollment_dir={store} runtime_dir={runtime} allow_service={name} {options}\n"
                f"account required {module} allow_service={name}\n"
            )
        (conf / "bad-argument").write_text(
            f"auth required {module} enrollment_dir={store} runtime_dir={runtime} allow_service=\n"
        )
        socket_path = runtime / SOCKET

        def pam(service=SERVICE, account="nobody", remote="", account_only=False):
            mode = "account" if account_only else "auth"
            return sp.Popen(SCRIPT + [mode, str(conf), service, account, remote], stdout=sp.PIPE, text=True, **USER)

        def result(process, expected):
            output, _ = process.communicate(timeout=10)
            assert process.returncode == 0
            assert output.strip() == str(expected), (output, expected)

        def sign(request, key=test_key):
            assert request["version"] == 2 and request["operation"] == "sign"
            challenge = request["challenge"]
            assert challenge["pc"] == enrollment["pc"]
            assert challenge["phone"] == enrollment["phone"]
            assert challenge["uid"] == enrollment["uid"]
            assert len(challenge["nonce"]) == 32
            transcript = (
                b"nectarlink/linux-unlock/v1\0" + bytes(challenge["pc"]) + bytes(challenge["phone"])
                + challenge["uid"].to_bytes(4, "big") + bytes(challenge["nonce"])
            )
            signature = sp.check_output(["openssl", "dgst", "-sha256", "-sign", key], input=transcript)
            return json.dumps(dict(version=2, signature=list(signature))).encode()

        @contextlib.contextmanager
        def broker(attempts=1, credentials=USER, mode="relay"):
            with sp.Popen(
                SCRIPT + [mode, str(socket_path), str(attempts)],
                stdin=sp.PIPE, stdout=sp.PIPE, text=True, **credentials
            ) as server:
                try:
                    assert server.stdout.readline().strip() == "ready"
                    yield server
                finally:
                    if server.poll() is None:
                        server.kill()
                    socket_path.unlink(missing_ok=True)

        def send(server, *payloads):
            server.stdin.write("".join(payload.hex() + "\n" for payload in payloads))
            server.stdin.flush()
            assert server.wait(timeout=10) == 0

        result(pam(), PAM_AUTHINFO_UNAVAIL)  # Relay missing: NectarLink isn't running.
        result(pam(service="kde-fingerprint"), PAM_AUTHINFO_UNAVAIL)
        with socket.socket(socket.AF_UNIX) as stale:
            stale.bind(str(socket_path))  # Left behind by a NectarLink that quit.
            os.chown(socket_path, ACCOUNT.pw_uid, ACCOUNT.pw_gid)
            os.chmod(socket_path, 0o600)
            result(pam(), PAM_AUTHINFO_UNAVAIL)
        socket_path.unlink()
        record.rename(store / "parked")
        result(pam(), PAM_AUTHINFO_UNAVAIL)  # Nothing enrolled for this account.
        (store / "parked").rename(record)
        result(pam(service="bad-argument"), PAM_AUTH_ERR)
        result(pam(account_only=True), 0)
        result(pam(service="kde-fingerprint", account_only=True), 0)
        result(pam(service="wrong-service", account_only=True), PAM_PERM_DENIED)
        result(pam(account="daemon", account_only=True), PAM_PERM_DENIED)
        result(pam(remote="remote.invalid", account_only=True), PAM_PERM_DENIED)
        with broker(2) as server:
            clients = [pam(), pam()]
            first, second = json.loads(server.stdout.readline())
            assert first["challenge"]["nonce"] != second["challenge"]["nonce"]
            reply = sign(first)
            send(server, reply, reply)
            outcomes = [int(client.communicate(timeout=10)[0]) for client in clients]
            assert sorted(outcomes) == [0, PAM_AUTH_ERR], outcomes
        with broker() as server:
            client = pam()
            json.loads(server.stdout.readline())
            send(server, reply)
            result(client, PAM_AUTH_ERR)  # Same signed response in a later transaction.
        with broker() as server:
            client = pam(service="kde-fingerprint")
            request, = json.loads(server.stdout.readline())
            send(server, sign(request))
            result(client, 0)  # Includes pam_setcred and pam_acct_mgmt with allow_service.
        with broker() as server:
            client = pam()
            request, = json.loads(server.stdout.readline())
            assert "wait_asleep" not in request
            # The phone made a new key, as after Face ID was set up anew, that nobody confirmed here.
            new_key = root / "new.key"
            sp.run(["openssl", "ecparam", "-name", "prime256v1", "-genkey", "-noout", "-out", new_key], check=True)
            send(server, sign(request, new_key))
            result(client, PAM_AUTH_ERR)
        with broker() as server:
            client = pam(service="waits-asleep")
            request, = json.loads(server.stdout.readline())
            assert request["wait_asleep"] is True
            send(server, sign(request))
            result(client, 0)

        def answer(server, payload=b""):
            server.stdin.write(payload.hex() + "\n")
            server.stdin.flush()

        result(pam(service="from-phone"), PAM_AUTHINFO_UNAVAIL)  # NectarLink isn't running.
        with broker(mode="hangs"):
            asked = time.monotonic()
            result(pam(service="from-phone"), PAM_AUTHINFO_UNAVAIL)  # It hangs: the stack may go on.
            assert time.monotonic() - asked < 5
        with broker(0, mode="taps") as server:
            client = pam(service="from-phone")
            line = json.loads(server.stdout.readline())
            assert line == dict(version=2, operation="wait", phone=enrollment["phone"]), line
            time.sleep(0.5)
            assert client.poll() is None  # Nothing is asked until the phone starts it.
            answer(server)
            result(client, PAM_AUTHINFO_UNAVAIL)  # NectarLink quit: the stack may go on.
        with broker(2, mode="taps") as server:
            client = pam(service="from-phone")
            server.stdout.readline()
            first = json.loads(server.stdout.readline())
            answer(server, reply)  # An old signature opens nothing, and the phone may start again.
            second = json.loads(server.stdout.readline())
            assert first["wait_asleep"] is True and second["wait_asleep"] is True
            assert first["challenge"]["nonce"] != second["challenge"]["nonce"]
            answer(server, sign(second))
            result(client, 0)
        with broker(5, mode="taps") as server:
            client = pam(service="from-phone")
            server.stdout.readline()
            for _ in range(5):
                server.stdout.readline()
                answer(server, reply)
            result(client, PAM_AUTH_ERR)  # Not for ever.
        for malformed in [b'{"success":true}', b'{"version":2,"signature":', b"", b" " * 1025]:
            with broker() as server:
                client = pam()
                json.loads(server.stdout.readline())
                send(server, malformed)
                result(client, PAM_AUTH_ERR)
        with broker(mode="hangup"):
            result(pam(), PAM_AUTH_ERR)  # Relay closed without reading: a denial, and the host keeps running.
        for revoke in (False, True):
            with broker() as server:
                client = pam()
                request, = json.loads(server.stdout.readline())
                if revoke:
                    record.unlink()  # Revoked mid-request: a denial, never unavailable.
                else:
                    replacement = store / "replacement"
                    replacement.write_bytes(record.read_bytes())
                    replacement.chmod(0o644)
                    replacement.replace(record)
                send(server, sign(request))
                result(client, PAM_AUTH_ERR)
            record.write_text(json.dumps(enrollment))
            record.chmod(0o644)
        with broker(credentials={}) as server:
            os.chown(socket_path, ACCOUNT.pw_uid, ACCOUNT.pw_gid)
            client = pam()
            assert json.loads(server.stdout.readline()) == [None]
            result(client, PAM_AUTH_ERR)  # Filesystem owner and actual peer differ.
        with broker():
            result(pam(service="wrong-service"), PAM_AUTH_ERR)
            result(pam(account="daemon"), PAM_AUTH_ERR)
            result(pam(remote="remote.invalid"), PAM_AUTH_ERR)
            record.chmod(0o666)
            result(pam(), PAM_AUTH_ERR)
            record.chmod(0o644)
            target = store / "target"
            record.rename(target)
            record.symlink_to(target)
            result(pam(), PAM_AUTH_ERR)
            record.unlink()
            target.rename(record)
            alternate_socket = runtime / "alternate"
            socket_path.rename(alternate_socket)
            socket_path.symlink_to(alternate_socket)
            result(pam(), PAM_AUTH_ERR)
            alternate_socket.unlink()
        print("Temporary PAM service accepted one fresh signature, also under an allowed kde-fingerprint service, waited for a sleeping phone and for the phone's own start where the service says so, reported a missing relay or enrollment as unavailable, and rejected replay, an unconfirmed new key, malformed replies, a relay that hung up, revoked or replaced enrollment, and mismatched bindings.")


if __name__ == "__main__":
    if sys.argv[1] == "auth":
        authenticate(*sys.argv[2:])
    elif sys.argv[1] == "account":
        authenticate(*sys.argv[2:], account_only=True)
    elif sys.argv[1] == "relay":
        relay(*sys.argv[2:])
    elif sys.argv[1] == "taps":
        taps(*sys.argv[2:])
    elif sys.argv[1] == "hangs":
        hangs(*sys.argv[2:])
    elif sys.argv[1] == "hangup":
        hangup(*sys.argv[2:])
    else:
        exercise(Path(sys.argv[1]).resolve())
