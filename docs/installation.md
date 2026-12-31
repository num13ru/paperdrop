# Install and use PaperDrop

Use a jailbroken **Kindle Paperwhite (12th generation, PW6)** running **firmware 5.17.1.0.4** with KUAL and the stock Wi-Fi driver. You’ll need a file manager that supports USB file transfers (MTP). [Compatibility and evidence](https://github.com/num13ru/paperdrop/blob/master/docs/compatibility.md)

## Install the release ZIP

1. Download the PW6 installation ZIP and `SHA256SUMS` from the same trusted [GitHub release](https://github.com/num13ru/paperdrop/releases). Compare the ZIP’s SHA-256 checksum with its entry using a checksum utility or `shasum -a 256`. If they match, unzip it on your computer.
2. Exit PaperDrop if it’s running, then connect the Kindle by USB. If `extensions/paperdrop` already exists, follow [Manual updates](#manual-updates) before copying anything.
3. Copy the `paperdrop` folder from the extracted `extensions` folder into the Kindle’s `extensions` folder. Check that `extensions/paperdrop/menu.json` and `extensions/paperdrop/bin/` are present. Safely eject the Kindle.

## Manual updates

1. After verifying and extracting the new ZIP, exit PaperDrop and connect the Kindle by USB. Back up the entire `extensions/paperdrop` folder to your computer and verify the backup.
2. Replace only `extensions/paperdrop` with the new folder. Leave other extensions and the separate `/paperdrop` data folder alone.
3. Reapply any custom settings from your backup to the new `bin/receive.json`, then safely eject the Kindle.

Manual updates have no automatic rollback. If copying is interrupted, finish copying the complete folder or restore the backup before launching.

## Optional command-line installer

For verified transfers and rollback, run the bundled script from the extracted ZIP or a [prepared source checkout](https://github.com/num13ru/paperdrop/blob/master/docs/containerless-kindle-build.md). You need Bash, Python 3, `file`, `llvm-readelf`, `sha256sum` or `shasum`, and the [mtp-rs CLI](https://crates.io/crates/mtp-rs-cli) on PATH. With Nix and mtp-rs available, `nix develop path:.` supplies the verification tools in the extracted ZIP.

Run `bash scripts/deploy.sh verify` to check the executable and firmware helpers. Connect the Kindle and run `mtp-rs devices`. Replace `LOCATION` with the Kindle’s current decimal or hexadecimal USB location.

```sh
bash scripts/deploy.sh install LOCATION
```

For an existing installation, use `update` instead of `install`. It preserves settings, modules and the diagnostic binary. If activation fails, reconnect, check the location again and run `bash scripts/deploy.sh rollback LOCATION` to restore the previous verified UI. A partial first install has no rollback pair.

## Receive your first file

1. Disconnect USB, then select **PaperDrop → Launch PaperDrop** in KUAL.
2. Leave sender Wi-Fi and Bluetooth on. Wait for the Kindle to show that PaperDrop is available. Share a small, nonprivate TXT file using the Apple device’s system AirDrop picker and select **PaperDrop**.
3. Check the offer on the Kindle. Tap **Accept**, or choose **Keep both** or **Replace existing** when a collision allows it. **Keep both** saves the incoming copy with an available numbered suffix.
4. Wait for the saved filename. The default destination is `/mnt/us/documents`. Tap **EXIT**, let the Kindle interface return, and then reconnect USB if you want to inspect or verify the file.

The Kindle’s ordinary Wi-Fi connection is paused for the session. Use **Launch PaperDrop** for routine receiving. **Receive for 120 seconds** is a diagnostic action that automatically accepts eligible offers. [Security model](https://github.com/num13ru/paperdrop/blob/master/SECURITY.md) · [Receiver settings](https://github.com/num13ru/paperdrop/blob/master/docs/containerless-kindle-build.md#configure-the-receiver)

## Recover after an interruption

An interrupted transfer needs to be sent again. Let PaperDrop and its radio watchdog finish cleanup before relaunching. If PaperDrop reports a blocked radio session, run **PaperDrop → Recover interrupted receive** in KUAL. It can clear a helper-only leftover state when the connection manager is running normally and no PaperDrop monitor interface, TUN, or lock remains.

If recovery is refused or a marker persists, leave it in place and use **Show status**. With the optional installer, run `bash scripts/deploy.sh fetch LOCATION` over USB to retrieve the report. **Check capabilities** runs read-only checks and records target, driver, destination, privilege, recovery, and TLS status. [Recovery implementation](https://github.com/num13ru/paperdrop/blob/master/radio/src/session.rs)

While PaperDrop is stopped, check the destination for stale hidden `.paperdrop-*` directories after abrupt termination. Before removing one, confirm the directory belongs to the interrupted run and check for a replacement backup you may need.

## Uninstall

Exit PaperDrop and resolve any pending radio recovery before removing its launcher. Connect the correct Kindle and remove `/extensions/paperdrop` using an MTP file manager. Reports and local identity are kept separately in `/paperdrop` on the Kindle’s USB-visible storage. Remove that directory only after retaining any reports you need and confirming it has no pending recovery marker. Received files remain in the configured destination.
