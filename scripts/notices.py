"""Generate one notice file for the full Cargo source bundle and both platforms."""
import json
from pathlib import Path
import subprocess


def is_notice(path):
    name = path.name.lower()
    return (
        path.parent.name == "LICENSES"
        or name.startswith(("license", "licence", "copying", "notice", "copyright"))
        or name.endswith((".license", "_license"))
    ) and path.suffix != ".rs" and path.is_file()


root = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1"], cwd=root
))
output = root / "target/packages"
output.mkdir(parents=True, exist_ok=True)
sections = [
    "AniTrack | GPL-3.0-or-later | Copyright 2026 AniTrack contributors\n"
    "https://github.com/4ndrs/anitrack\n"
    "The combined executable uses Slint under GPL-3.0-only. See LICENSE.\n"
    "The matching source archive includes Cargo sources for all targets,\n"
    "including build tools and platform-specific crates. Third-party\n"
    "components retain their own licenses.",
]
for name, path in [
    ("Inter and Cantarell | SIL Open Font License", "packaging/fonts-OFL.txt"),
    ("Linux AppImage | type2-runtime fedfad5", "packaging/linux/runtime-LICENSE"),
]:
    sections.append(name + "\n" + (root / path).read_text(encoding="utf-8"))

# Group identical texts, preserving distinct attributions and nested notices.
texts = {}
for pkg in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
    if pkg["id"] == metadata["resolve"]["root"]:
        continue
    label = f'{pkg["name"]} {pkg["version"]}'
    folder = Path(pkg["manifest_path"]).parent
    files = {path for path in folder.rglob("*") if is_notice(path)}
    if pkg["license_file"]:
        files.add(folder / pkg["license_file"])
    if not pkg["license"] and not files:
        raise SystemExit(f"Review missing license for {label}")
    info = [label, pkg["license"], ", ".join(pkg["authors"]), pkg["repository"]]
    if pkg["name"] == "clipboard-win":
        info.append("See error-code / LICENSE for the Boost Software License 1.0.")
    elif not files:
        info.append("No standalone notice supplied. See the crate source in vendor/.")
    sections.append(" | ".join(x for x in info if x))
    for file in sorted(files):
        text = file.read_text(encoding="utf-8").strip()
        texts.setdefault(text, []).append(f"{label} / {file.relative_to(folder)}")

for text, sources in texts.items():
    sections.append("\n".join(sources) + "\n\n" + text)
(output / "THIRD-PARTY-NOTICES.txt").write_text("\n\n".join(sections) + "\n", encoding="utf-8")
