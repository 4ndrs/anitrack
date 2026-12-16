"""Generate one notice file for the full Cargo source bundle and both platforms."""
import json
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1"], cwd=root
))
output = root / "target/packages"
output.mkdir(parents=True, exist_ok=True)
sections = [
    "AniTrack | GPL-3.0-or-later | Copyright 2026 AniTrack contributors\n"
    "https://github.com/4ndrs/anitrack\n"
    "See LICENSE for the GNU GPL. The matching source archive includes Cargo\n"
    "sources for all targets, including build tools and platform-specific crates.\n"
    "Third-party components retain their own licenses.",
]
for name, path in [
    ("Tailwind CSS", "packaging/tailwind-LICENSE"),
    ("Linux AppImage | libxdo", "packaging/linux/libxdo-COPYRIGHT"),
    ("Linux AppImage | type2-runtime fedfad5", "packaging/linux/runtime-LICENSE"),
]:
    sections.append(name + "\n" + (root / path).read_text())

# Group identical texts, preserving distinct attributions and NOTICE files.
texts = {}
for pkg in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
    if pkg["id"] == metadata["resolve"]["root"]:
        continue
    label = f'{pkg["name"]} {pkg["version"]}'
    folder = Path(pkg["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and
                   f.name.lower().startswith(("license", "licence", "copying", "notice", "copyright")))
    if pkg["license_file"]:
        files = sorted(set(files + [folder / pkg["license_file"]]))
    if not pkg["license"] and not files:
        raise SystemExit(f"Review missing license for {label}")
    info = [label, pkg["license"], ", ".join(pkg["authors"]), pkg["repository"]]
    if not files:
        info.append("No standalone notice supplied. See the crate source in vendor/.")
    sections.append(" | ".join(x for x in info if x))
    for file in files:
        text = file.read_text(encoding="utf-8").strip()
        texts.setdefault(text, []).append(f"{label} / {file.name}")

for text, sources in texts.items():
    sections.append("\n".join(sources) + "\n\n" + text)
(output / "THIRD-PARTY-NOTICES.txt").write_text("\n\n".join(sections) + "\n", encoding="utf-8")
