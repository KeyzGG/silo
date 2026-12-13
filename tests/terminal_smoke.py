"""Exercise a Linux release binary in a real pseudo-terminal without network access."""

import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import termios
import time


def exercise(binary, directory, master, slave):
    termios.tcsetwinsize(slave, (24, 80))
    pending = bytearray()

    def expect(text):
        marker = text.encode()
        deadline = time.monotonic() + 10
        while marker not in pending:
            ready, _, _ = select.select([master], [], [], max(0, deadline - time.monotonic()))
            if not ready:
                raise TimeoutError(f"Terminal did not show {text!r}")
            pending.extend(os.read(master, 65536))
        del pending[:pending.index(marker) + len(marker)]

    def click(column, row):
        # SGR mouse reports are one-based. A physical click includes a release.
        os.write(master, f"\033[<0;{column};{row}M\033[<0;{column};{row}m".encode())

    started = time.monotonic()
    child = subprocess.Popen([binary], cwd=directory, stdin=slave, stdout=slave, stderr=slave)
    try:
        expect("\033[?1006h")
        expect("Enter send")
        print(f"Time to first frame: {(time.monotonic() - started) * 1000:.1f} ms")
        print(f"Binary size: {binary.stat().st_size} bytes")
        click(22, 6)
        expect("Ctrl")
        os.write(master, b"\033[200~https://example.invalid/\033[201~")
        click(24, 5)
        expect("POST")
        click(71, 1)
        expect("Saved")
        os.write(master, b"\033OQ")  # F2 releases the mouse for terminal selection.
        expect("\033[?1006l")
        os.write(master, b"\033OQ")
        expect("\033[?1006h")
        click(55, 1)
        expect("Ctrl")
        os.write(master, b"Second")
        click(3, 3)
        expect("Enter send")
        click(71, 1)
        expect("Saved")
        os.write(master, b"q")
        expect("\033[?1006l")
        if child.wait(timeout=5) != 0:
            raise RuntimeError("Silo exited unsuccessfully")
        data = json.loads((Path(directory) / "silo.local.json").read_text())
        assert data[0]["url"] == "https://example.invalid/"
        assert data[0]["method"] == "POST"
        assert data[1]["name"] == "Second"
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as workdir:
        master_fd, slave_fd = pty.openpty()
        try:
            exercise(Path(sys.argv[1]).resolve(), workdir, master_fd, slave_fd)
        finally:
            os.close(master_fd)
            os.close(slave_fd)
