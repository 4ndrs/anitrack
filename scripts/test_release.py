"""Offline release checks. No signing identity, GitHub token or Apple account needed."""
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

import release


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.build = release.Build("v1.2.3", 42, self.root)

    def test_only_the_successful_tag_build_is_accepted(self):
        run = dict(path=".github/workflows/release.yml", event="push", head_branch="v1.2.3",
                   head_sha="abc", head_repository={"full_name": "4ndrs/anitrack"},
                   status="completed", conclusion="success")
        self.build.check_run(run, "abc")
        for key, value in [("event", "workflow_dispatch"), ("head_sha", "other"),
                           ("head_branch", "main"), ("path", "other.yml"),
                           ("head_repository", {"full_name": "other/repo"}),
                           ("conclusion", "failure"), ("status", "queued")]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.build.check_run({**run, key: value}, "abc")

    def test_only_release_assets_use_the_binary_accept_header(self):
        with patch("subprocess.run") as command:
            release.download("repos/owner/repo/actions/artifacts/1/zip", self.root / "build")
            self.assertNotIn("-H", command.call_args.args[0])
            release.download("repos/owner/repo/releases/assets/2", self.root / "asset")
            self.assertIn("Accept: application/octet-stream", command.call_args.args[0])

    def test_team_timestamp_and_runtime_are_all_required(self):
        app = self.root / "AniTrack.app"
        info = ("Identifier=dev.4ndrs.anitrack\nCodeDirectory v=20500 flags=0x10000(runtime)\n"
                "Authority=Developer ID Application: Example (TESTTEAM01)\nTimestamp=example")
        with patch.dict("os.environ", ANITRACK_TEAM_ID="TESTTEAM01"), \
                patch.object(release.mac, "run", return_value=info) as run:
            release.mac.verify_signature(app, release.mac.BUNDLE)
            for field in ("TESTTEAM01", "Timestamp", "runtime", "Developer ID Application"):
                run.return_value = info.replace(field, "other")
                with self.subTest(field=field), self.assertRaises(ValueError):
                    release.mac.verify_signature(app, release.mac.BUNDLE)

    def test_zip_digest_and_exact_file_set_are_required_before_extraction(self):
        archive = self.root / "artifact.zip"
        with zipfile.ZipFile(archive, "w") as z:
            z.writestr("LICENSE", b"original")
        digest = "sha256:" + release.sha(archive)
        release.unpack(archive, digest, ["LICENSE"], self.root)
        self.assertEqual((self.root / "LICENSE").read_bytes(), b"original")
        with zipfile.ZipFile(archive, "a") as z:
            z.writestr("../unexpected", b"extra")
        for expected in [digest, "sha256:" + release.sha(archive)]:
            with self.assertRaises(ValueError):
                release.unpack(archive, expected, ["LICENSE"], self.root)

    def test_checksums_cover_the_exact_final_bytes(self):
        for name in self.build.files:
            (self.root / name).write_bytes(b"input")
        before = self.build.checksums(self.root)
        dmg = self.root / "AniTrack-1.2.3-arm64.dmg"
        dmg.write_bytes(b"stapled")
        after = self.build.checksums(self.root)
        self.assertNotEqual(before, after)
        self.assertIn(release.sha(dmg), after)
        dmg.unlink()
        with self.assertRaises(ValueError):
            self.build.checksums(self.root)

    def test_signing_requires_the_trusted_tag_signer(self):
        with patch.dict("os.environ", ANITRACK_TAG_SIGNER="A" * 40), \
                patch("subprocess.run") as verify, patch("release.gh") as github:
            verify.return_value.stderr = "[GNUPG:] VALIDSIG " + "B" * 40
            with self.assertRaisesRegex(ValueError, "signer"):
                self.build.verify_tag()
            github.assert_not_called()

    def test_rejected_submission_cannot_be_stapled(self):
        with patch.dict("os.environ", ANITRACK_NOTARY_PROFILE="test"), \
                patch.object(release.mac, "run", return_value='{"status":"Invalid"}') as run:
            with self.assertRaisesRegex(ValueError, "not accepted"):
                release.mac.notarize(self.root / "test.dmg", "arm64", "1.2.3")
            run.assert_called_once()

    def test_incomplete_notarization_can_resume_but_cannot_create_a_draft(self):
        def inputs(tmp):
            for name in self.build.files:
                (tmp / name).write_bytes(b"ci")
            return self.build.checksums(tmp)

        def execute(step):
            with tempfile.TemporaryDirectory(dir=self.root) as tmp:
                self.build.execute(step, Path(tmp))

        def sign(_, path, arch, version):
            path.write_bytes(b"signed")

        submissions = []

        def notarize(path, arch, version):
            submissions.append(arch)
            if len(submissions) == 2:
                raise ValueError("interrupted")
            path.write_bytes(b"stapled")

        with patch.object(self.build, "inputs", inputs), patch.object(release.mac, "inspect"), \
                patch.object(release.mac, "sign", sign), patch.object(release.mac, "notarize", notarize), \
                patch("subprocess.run") as command:
            execute("sign")
            with self.assertRaisesRegex(ValueError, "interrupted"):
                execute("notarize")
            self.assertFalse(self.build.dist.exists())
            with self.assertRaises(FileNotFoundError):
                execute("draft")
            execute("notarize")
            self.assertEqual(submissions, ["arm64", "x86_64", "x86_64"])
            dist = self.build.dist
            self.assertEqual((dist / "SHA256SUMS").read_text(), self.build.checksums(dist))
            for name in self.build.files:
                expected = b"stapled" if name.endswith(".dmg") else b"ci"
                self.assertEqual((dist / name).read_bytes(), expected)
            (dist / "LICENSE").write_bytes(b"modified")
            (dist / "SHA256SUMS").write_text(self.build.checksums(dist))
            with self.assertRaisesRegex(ValueError, "Changed file"):
                execute("draft")
            command.assert_not_called()

    def test_incorrect_draft_bytes_block_publication(self):
        names = self.build.files + ["SHA256SUMS"]
        self.build.dist.mkdir()
        for name in names:
            (self.build.dist / name).write_bytes(b"verified")
        draft = dict(tag_name=self.build.tag, draft=True,
                     assets=[dict(id=i, name=n) for i, n in enumerate(names)])

        def download(endpoint, path):
            path.write_bytes(b"mismatch")

        with patch("release.gh", side_effect=[{"databaseId": 1}, draft]) as github, \
                patch("release.download", download):
            with self.assertRaisesRegex(ValueError, "Download mismatch"):
                self.build.publish()
            self.assertEqual(github.call_count, 2)

    def test_gatekeeper_must_explicitly_accept_notarization(self):
        for result in ("assessments disabled", "source=Developer ID", ""):
            with patch.object(release.mac, "run", return_value=result), self.assertRaises(ValueError):
                release.mac.assess(self.root / "test.dmg", "open")

    def test_publication_rechecks_tag_and_downloads_both_before_and_after(self):
        events = []

        def downloads(draft):
            events.append("draft" if draft else "public")
            return "releases/123"

        with patch.object(self.build, "verify_downloads", downloads), \
                patch.object(self.build, "verify_tag", lambda: events.append("tag")), \
                patch("release.gh", side_effect=lambda *args: events.append(args)):
            self.build.publish()
        self.assertEqual(events, ["draft", "tag", ("api", "-X", "PATCH", "releases/123",
                                                  "-F", "draft=false"), "public"])

    def test_failed_draft_verification_never_publishes(self):
        with patch.object(self.build, "verify_downloads", side_effect=ValueError), \
                patch("release.gh") as github:
            with self.assertRaises(ValueError):
                self.build.publish()
            github.assert_not_called()


if __name__ == "__main__":
    unittest.main()
