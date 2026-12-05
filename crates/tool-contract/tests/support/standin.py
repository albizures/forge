"""A stand-in Tool with no store, for the conformance helper's tests.

Usage: standin.py <name> <flaws> <tool args...>

<flaws> is a comma-separated list of the contract rules to break, or "none". Each daemon appends
its pid to the file named by STANDIN_PIDS, if set.
"""

import fcntl
import json
import os
import signal
import socket
import sys
import time

name = sys.argv[1]
flaws = set(sys.argv[2].split(","))
args = sys.argv[3:]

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
    if "no-restart" in flaws and os.path.exists(os.path.join(directory, "stopped")):
        print("the directory is still locked", file=sys.stderr)
        sys.exit(1)
    path = os.path.join(directory, name + ".sock")
    if len(path.encode()) > 107:
        print("socket path too long: " + path, file=sys.stderr)
        sys.exit(8 if "long-exits-8" in flaws else 2)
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
    if not os.path.isdir(directory) or not os.listdir(directory):
        print("nothing to restore")
        return
    if "restore-ignores-lock" not in flaws:
        lock(directory)
    print("nothing to restore")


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
