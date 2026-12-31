"""Launch the installed-style desktop entry against an isolated waiting socket."""
from pathlib import Path
import socket
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
entry = root / "packaging/linux/anitrack.desktop"
binary = root / "target/debug/anitrack"
scheme = "dev.4ndrs.anitrack"
if not binary.is_file():
    raise SystemExit("Build the debug binary first")
if f"MimeType=x-scheme-handler/{scheme};" not in entry.read_text().splitlines():
    raise SystemExit("Missing browser sign-in scheme")
subprocess.run(["desktop-file-validate", entry], check=True)

with tempfile.TemporaryDirectory() as home, socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as waiting:
    env = dict(HOME=home, XDG_RUNTIME_DIR=home, PATH=f"{binary.parent}:/usr/bin:/bin")
    waiting.bind(f"{home}/anitrack-signin")
    waiting.settimeout(10)
    uri = f"{scheme}:/signin?reply=sample_A-1"
    subprocess.run(["gio", "launch", entry, uri], env=env, check=True, timeout=10)
    if waiting.recv(1024) != uri.encode():
        raise SystemExit("Unexpected sign-in callback")
    if (Path(home) / ".local/share/anitrack").exists():
        raise SystemExit("The callback started a new library")
