"""Local macOS steps. Never run these with a signing identity in CI."""
import json
import os
import plistlib
import re
import subprocess
import tempfile
from contextlib import contextmanager
from pathlib import Path

BUNDLE = "dev.4ndrs.anitrack"


def run(*args):
    # Keep certificate details and notary responses on the signing Mac.
    result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if result.returncode:
        raise ValueError(f"{args[0]} {args[1]} failed for {Path(args[-1]).name}")
    return result.stdout


@contextmanager
def mounted(image):
    run("hdiutil", "verify", image)
    with tempfile.TemporaryDirectory() as tmp:
        mount = Path(tmp) / "volume"
        run("hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, image)
        try:
            yield mount / "AniTrack.app"
        finally:
            run("hdiutil", "detach", mount)


def verify_signature(path, identifier, adhoc=False):
    run("codesign", "--verify", "--deep", "--strict", path)
    info = run("codesign", "--display", "--verbose=4", path)
    if f"Identifier={identifier}" not in info.splitlines():
        raise ValueError(f"Unexpected identifier for {path.name}")
    if adhoc:
        if "Signature=adhoc" not in info.splitlines():
            raise ValueError("Expected an ad hoc CI input")
        return
    team = os.environ["ANITRACK_TEAM_ID"]
    if not (re.fullmatch("[A-Z0-9]{10}", team)
            and re.search(rf"^Authority=Developer ID Application: .* \({team}\)$", info, re.M)
            and re.search(r"^Timestamp=.+", info, re.M)):
        raise ValueError(f"Wrong team, signing authority or timestamp for {path.name}")
    if path.suffix == ".app" and not re.search(r"^CodeDirectory .*\bruntime\b", info, re.M):
        raise ValueError("Hardened runtime is missing")


def assess(path, kind, *options):
    verdict = run("spctl", "--assess", "--verbose=4", "--type", kind, *options, path)
    if "source=Notarized Developer ID" not in verdict.splitlines():
        raise ValueError(f"Missing Gatekeeper approval for {path.name}")


def inspect(image, arch, version, stage):
    if stage != "adhoc":
        verify_signature(image, BUNDLE + ".dmg")
    if stage == "stapled":
        run("xcrun", "stapler", "validate", image)
        assess(image, "open", "--context", "context:primary-signature")
    with mounted(image) as app:
        contents = app / "Contents"
        binary = contents / "MacOS/anitrack"
        info = plistlib.loads((contents / "Info.plist").read_bytes())
        if (info["CFBundleIdentifier"] != BUNDLE or info["CFBundleExecutable"] != "anitrack"
                or info["CFBundleVersion"] != version or info["CFBundleShortVersionString"] != version
                or run("lipo", "-archs", binary).strip() != arch):
            raise ValueError(f"Unexpected app in {image.name}")
        verify_signature(app, BUNDLE, adhoc=stage == "adhoc")
        if stage == "stapled":
            assess(app, "execute")
    print(f"Verified {stage} {image.name}")


def sign(source, image, arch, version):
    identity = os.environ["ANITRACK_IDENTITY"]
    if not re.fullmatch("[A-Z0-9]{10}", os.environ["ANITRACK_TEAM_ID"]):
        raise ValueError("Specify the expected Apple team")
    if not re.fullmatch("[a-fA-F0-9]{40}", identity):
        raise ValueError("Specify the Developer ID Application certificate fingerprint")
    with tempfile.TemporaryDirectory() as tmp:
        volume = Path(tmp)
        app = volume / "AniTrack.app"
        with mounted(source) as original:
            run("ditto", original, app)
        (volume / "Applications").symlink_to("/Applications")
        run("codesign", "--force", "--options", "runtime", "--timestamp", "--sign", identity, app)
        verify_signature(app, BUNDLE)
        run("hdiutil", "create", "-volname", "AniTrack", "-srcfolder", volume, "-format", "UDZO", image)
    run("codesign", "--timestamp", "--identifier", BUNDLE + ".dmg", "--sign", identity, image)
    inspect(image, arch, version, "signed")


def notarize(image, arch, version):
    result = json.loads(run("xcrun", "notarytool", "submit", "--keychain-profile",
                            os.environ["ANITRACK_NOTARY_PROFILE"], "--wait",
                            "--output-format", "json", image))
    if result["status"] != "Accepted":
        raise ValueError(f"Notarization was not accepted for {image.name}")
    run("xcrun", "stapler", "staple", image)
    inspect(image, arch, version, "stapled")
