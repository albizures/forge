"""A stand-in Tool, for the conformance helper's tests.

Usage: standin.py <name> <store|no-store> <flaws> <tool args...>

With "store", the Tool keeps a toy store in its directory: the file `store` holds the store's
version as text. This build opens version 1 and creates it in a fresh directory; a higher version
is newer, and the migration from version 0 always fails. `backups/<n>` hold older stores, each its
version as text, and the newest one this build can open is the one with the highest <n>. Restore
sets a newer store aside as `set-aside/store-<version>-<ns>`.

<flaws> is a comma-separated list of the contract rules to break, or "none". Each daemon appends
its pid to the file named by STANDIN_PIDS, if set.
"""

import fcntl
import json
import os
import shutil
import signal
import socket
import sys
import time

name = sys.argv[1]
has_store = sys.argv[2] == "store"
flaws = set(sys.argv[3].split(","))
args = sys.argv[4:]

STORE_VERSION = 1

IDENTITY = json.dumps(
    {
        "name": name,
        "version": "1.2.3",
        "commit": "0123456789abcdef0123456789abcdef01234567",
        "dirty": False,
        "contract": 1,
    }
)


def lock(directory):
    """Takes the directory's exclusive lock, or exits 1."""
    handle = open(os.path.join(directory, "lock"), "w")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print("the directory is locked by another process", file=sys.stderr)
        sys.exit(1)
    return handle


def store_version(path):
    with open(path) as handle:
        return int(handle.read().strip())


def open_store(directory, bind):
    """Opens the toy store, creating it if missing, or exits 8 when it cannot."""
    path = os.path.join(directory, "store")
    if not os.path.exists(path):
        with open(path, "w") as handle:
            handle.write(str(STORE_VERSION))
    version = store_version(path)
    if version > STORE_VERSION:
        print("the store is newer than this build", file=sys.stderr)
        sys.exit(1 if "newer-exits-1" in flaws else 8)
    if version < STORE_VERSION:
        if "migration-binds-first" in flaws:
            bind()
        print("the store's migration failed", file=sys.stderr)
        sys.exit(8)


def daemon(directory):
    pids = os.environ.get("STANDIN_PIDS")
    if pids:
        with open(pids, "a") as handle:
            print(os.getpid(), file=handle)
    started = int(time.time() * 1000)
    if "started-early" in flaws:
        started -= 60_000
    os.makedirs(directory, mode=0o755 if "dir-mode" in flaws else 0o700, exist_ok=True)
    if "second-exits-8" in flaws and os.path.exists(os.path.join(directory, "running")):
        print("refusing a store in use", file=sys.stderr)
        sys.exit(8)
    held = lock(directory)
    if "restore-blocks-start" in flaws and os.path.exists(os.path.join(directory, "blocked")):
        print("a restore left the directory blocked", file=sys.stderr)
        sys.exit(1)
    if "no-restart" in flaws and os.path.exists(os.path.join(directory, "stopped")):
        print("the directory is still locked", file=sys.stderr)
        sys.exit(1)
    path = os.path.join(directory, name + ".sock")
    if len(path.encode()) > 107:
        print("socket path too long: " + path, file=sys.stderr)
        sys.exit(8 if "long-exits-8" in flaws else 2)
    if has_store:
        open_store(directory, lambda: socket.socket(socket.AF_UNIX).bind(path))
    if "keep-stale" not in flaws and os.path.lexists(path):
        os.unlink(path)
    listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    listener.bind(path)
    os.chmod(path, 0o644 if "socket-mode" in flaws else 0o600)
    listener.listen()
    open(os.path.join(directory, "running"), "w").close()

    def stop(_signal, _frame):
        listener.close()
        if "leave-socket" not in flaws:
            os.unlink(path)
        os.unlink(os.path.join(directory, "running"))
        open(os.path.join(directory, "stopped"), "w").close()
        held.close()
        sys.exit(3 if "term-exits-3" in flaws else 0)

    signal.signal(signal.SIGTERM, stop)
    identity = json.loads(IDENTITY)
    if "status-identity" in flaws:
        identity["version"] = "9.9.9"
    body = json.dumps({"identity": identity, "started": started}).encode()
    answer = (
        b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n"
        + b"content-length: %d\r\nconnection: close\r\n\r\n" % len(body)
        + body
    )
    print(name + " started", file=sys.stderr)
    while True:
        connection, _ = listener.accept()
        with connection:
            head = b""
            while b"\r\n\r\n" not in head:
                chunk = connection.recv(1024)
                if not chunk:
                    break
                head += chunk
            connection.sendall(answer)


def restore(directory):
    # A missing directory is checked for before the lock, which would create it.
    if not os.path.isdir(directory):
        print("nothing to restore")
        return
    # Taking the lock creates the lock file, in an empty directory too.
    if "restore-ignores-lock" not in flaws:
        lock(directory)
    if "restore-deletes" in flaws:
        stopped = os.path.join(directory, "stopped")
        if os.path.exists(stopped):
            os.unlink(stopped)
    if "restore-blocks-start" in flaws:
        open(os.path.join(directory, "blocked"), "w").close()
    store = os.path.join(directory, "store")
    if not has_store or not os.path.exists(store):
        print("nothing to restore")
        return
    version = store_version(store)
    if version <= STORE_VERSION:
        print("the store is one this build can open")
        return
    backups_dir = os.path.join(directory, "backups")
    backups = []
    if os.path.isdir(backups_dir) and "restore-ignores-backup" not in flaws:
        for entry in os.listdir(backups_dir):
            backup = os.path.join(backups_dir, entry)
            if store_version(backup) <= STORE_VERSION:
                backups.append((int(entry), backup))
    set_aside = os.path.join(directory, "set-aside")
    if not backups:
        if "no-backup-downgrades" in flaws:
            with open(store, "w") as handle:
                handle.write(str(STORE_VERSION))
        if "no-backup-sets-aside" in flaws:
            os.makedirs(set_aside, exist_ok=True)
            os.rename(store, os.path.join(set_aside, "store"))
        print("no backup this build can open")
        sys.exit(0 if "no-backup-exits-0" in flaws else 1)
    if "restore-keeps-store" in flaws:
        print("restored")
        return
    number, newest = max(backups)
    os.makedirs(set_aside, exist_ok=True)
    os.rename(store, os.path.join(set_aside, "store-%d-%d" % (version, time.time_ns())))
    shutil.copyfile(newest, store)
    print("restored backup %d" % number)


match args:
    case ["contract", "identity"]:
        print(IDENTITY)
    case ["daemon", "run", "--dir", directory]:
        daemon(directory)
    case ["contract", "restore", "--dir", directory]:
        restore(directory)
    case _:
        print("unexpected arguments: %r" % args, file=sys.stderr)
        sys.exit(64)
