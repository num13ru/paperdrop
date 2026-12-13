#!/usr/bin/env python3
"""Exercise the deployment script with a filesystem-backed MTP test double."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
PACKAGE = Path("extensions/paperdrop")
BINARY = PACKAGE / "bin/paperdrop.app"
DIAGNOSTIC = BINARY.with_name("paperdrop")
PREVIOUS = BINARY.with_name("paperdrop.app.previous")
MENU = PACKAGE / "menu.json"
HELPERS = Path("artifacts/hardware/milestone-2b/target-build")
# These fixture markers stand in for the firmware-matched install artifacts.
HELPER_DIGESTS = {
    b"rx-helper": "ab4ce79ee6d5a000dbe4098a6064eeb6a66f594cc6aac2caf6121373856cbc5c",
    b"tx-helper": "1004b520cef8884503bf855f832724821df06cb40b02ca9fe65ea7f11fa193c3",
}


def checksum(data):
    return (hashlib.sha256(data).hexdigest() + "\n").encode()


def fake_mtp(argv):
    action, location_flag, location, *args = argv
    assert (location_flag, location) == ("--location", "0x1234")
    remote = Path(os.environ["PAPERDROP_TEST_REMOTE"])
    match action, args:
        case "ls", ["--json", folder]:
            items = (remote / folder.lstrip("/")).iterdir()
            print(json.dumps({"objects": [{"filename": item.name} for item in items]}))
        case "get", [source, destination]:
            if source == os.environ.get("PAPERDROP_TEST_FAIL_GET"):
                return 1
            shutil.copyfile(remote / source.lstrip("/"), destination)
        case "put", [source, destination, "--replace", "--verify"]:
            target = remote / destination.lstrip("/")
            with (remote / "writes.log").open("a") as log:
                print(destination, file=log)
            data = Path(source).read_bytes()
            if destination == f"/{BINARY}" and data == b"new":
                if os.environ.get("PAPERDROP_TEST_FAIL_ACTIVATION"):
                    target.unlink(missing_ok=True)
                    return 1
            target.write_bytes(data)
            assert target.read_bytes() == data
        case _:
            raise AssertionError(f"Unexpected MTP invocation: {action} {args}")
    return 0


class DeployTests(unittest.TestCase):
    def setUp(self):
        scratch = Path(self.enterContext(tempfile.TemporaryDirectory()))
        checkout = scratch / "checkout"
        scripts = checkout / "scripts"
        scripts.mkdir(parents=True)
        self.deploy = scripts / "deploy.sh"
        shutil.copyfile(ROOT / "scripts/deploy.sh", self.deploy)
        (scripts / "check-elf.sh").write_text("test -s \"$1\"\n")
        for kind in ("rx", "tx"):
            helper = checkout / HELPERS / f"{kind}-helper/kodrop_{kind}_probe.ko"
            helper.parent.mkdir(parents=True)
            helper.write_bytes(f"{kind}-helper".encode())
        release = checkout / "target/armv7-unknown-linux-musleabihf/release/paperdrop"
        release.parent.mkdir(parents=True)
        release.write_bytes(b"new")
        shutil.copytree(ROOT / "kindle-extension", checkout / "kindle-extension")

        tools = scratch / "bin"
        tools.mkdir()
        for tool in ("mtp-rs", "sha256sum"):
            wrapper = tools / tool
            wrapper.write_text(
                f'#!/bin/sh\nexec "$PAPERDROP_TEST_PYTHON" "$PAPERDROP_TEST_FILE" {tool} "$@"\n'
            )
            wrapper.chmod(0o755)
        self.remote = scratch / "remote"
        shutil.copytree(ROOT / "kindle-extension/paperdrop", self.remote / PACKAGE)
        self.env = {
            **os.environ,
            "PATH": f"{tools}{os.pathsep}{os.environ['PATH']}",
            "PAPERDROP_TEST_REMOTE": str(self.remote),
            "PAPERDROP_TEST_PYTHON": sys.executable,
            "PAPERDROP_TEST_FILE": str(Path(__file__).resolve()),
        }
        self.write_pair(DIAGNOSTIC, b"diagnostic")
        self.write_pair(BINARY, b"old")

    def run_deploy(self, mode, *, success=True, **faults):
        result = subprocess.run(
            ["bash", self.deploy, mode, "0x1234"],
            env=self.env | faults,
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)

    def write_pair(self, path, data):
        (self.remote / path).write_bytes(data)
        (self.remote / f"{path}.sha256").write_bytes(checksum(data))

    def assert_pair(self, path, data):
        self.assertEqual((self.remote / path).read_bytes(), data)
        self.assertEqual((self.remote / f"{path}.sha256").read_bytes(), checksum(data))

    def test_update_retry_and_rollback(self):
        (self.remote / MENU).unlink()
        self.run_deploy("update")
        self.assert_pair(BINARY, b"new")
        self.assert_pair(PREVIOUS, b"old")
        self.assert_pair(DIAGNOSTIC, b"diagnostic")
        self.assertEqual(
            (self.remote / MENU).read_bytes(),
            (ROOT / "kindle-extension/paperdrop/menu.json").read_bytes(),
        )

        writes = self.remote / "writes.log"
        self.assertEqual(writes.read_text().splitlines()[-1], f"/{MENU}")
        writes.unlink()
        self.run_deploy("update")
        self.assertFalse(writes.exists())
        self.assert_pair(PREVIOUS, b"old")

        self.run_deploy("rollback")
        self.assert_pair(BINARY, b"old")
        self.assert_pair(PREVIOUS, b"old")
        self.assert_pair(BINARY.with_name("paperdrop.app.rolled-back"), b"new")

    def test_failed_activation_restores_active_pair(self):
        self.run_deploy("update", success=False, PAPERDROP_TEST_FAIL_ACTIVATION="1")
        self.assert_pair(BINARY, b"old")
        self.assert_pair(PREVIOUS, b"old")

    def test_rollback_recovers_an_interrupted_activation(self):
        self.write_pair(PREVIOUS, b"old")
        (self.remote / BINARY).unlink()
        self.run_deploy("update", success=False)
        self.assertFalse((self.remote / "writes.log").exists())
        self.run_deploy("rollback")
        self.assert_pair(BINARY, b"old")

    def test_rollback_refuses_a_corrupt_backup(self):
        self.write_pair(PREVIOUS, b"previous")
        (self.remote / PREVIOUS).write_bytes(b"corrupt")
        self.run_deploy("rollback", success=False)
        self.assert_pair(BINARY, b"old")
        self.assertFalse((self.remote / "writes.log").exists())

    def test_failed_read_keeps_existing_ui(self):
        self.run_deploy("update", success=False, PAPERDROP_TEST_FAIL_GET=f"/{BINARY}")
        self.assert_pair(BINARY, b"old")
        self.assertFalse((self.remote / "writes.log").exists())

    def test_missing_ui_bootstraps_from_diagnostics(self):
        (self.remote / BINARY).unlink()
        (self.remote / f"{BINARY}.sha256").unlink()
        self.run_deploy("update")
        self.assert_pair(BINARY, b"new")
        self.assert_pair(PREVIOUS, b"diagnostic")
        self.assert_pair(DIAGNOSTIC, b"diagnostic")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["sha256sum"]:
            data = sys.stdin.buffer.read()
            print(HELPER_DIGESTS.get(data, hashlib.sha256(data).hexdigest()) + "  -")
        case ["mtp-rs", *args]:
            sys.exit(fake_mtp(args))
        case _:
            unittest.main()
