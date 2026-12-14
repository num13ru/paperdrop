# Install and use PaperDrop

Use a jailbroken **Kindle Paperwhite (12th generation, PW6)** running **firmware 5.17.1.0.4** with KUAL and the stock Wi-Fi driver. You also need USB access to the Kindle through the host’s `mtp-rs` CLI and a nearby Apple device with AirDrop. [Compatibility and evidence](compatibility.md) · [mtp-rs CLI](https://crates.io/crates/mtp-rs-cli)

## Obtain the files

The documented installation uses a source checkout. Obtain the verified ARMv7 PaperDrop build and both firmware-matched `kodrop_rx_probe.ko` and `kodrop_tx_probe.ko` files at the paths expected by the deploy script. The project currently has no downloadable release archive. The build guide describes the Nix toolchain, exact output paths, and Linux helper build. The deployment script verifies the ELF and both helper digests before writing to the Kindle. [Build guide](containerless-kindle-build.md) · [Deploy script](../scripts/deploy.sh)

## Install over USB

From the checkout, connect the Kindle and run `mtp-rs devices`. Use the current USB location for the intended Kindle as a decimal or `0x`-prefixed value. Replace `KINDLE_USB_LOCATION` below with that value. Keep the existing Kindle USB configuration.

```sh
nix develop -c bash scripts/deploy.sh install KINDLE_USB_LOCATION
```

Use `update` for an existing PaperDrop installation. The script verifies the transfers and retains a checked previous UI build on update. For a failed update or interrupted activation, follow the [rollback instructions](containerless-kindle-build.md#roll-back-recover-or-fetch-a-report).

## Receive your first file

1. Disconnect USB, then select **PaperDrop → Launch PaperDrop** in KUAL.
2. Leave sender Wi-Fi and Bluetooth on. Wait for the Kindle to show that PaperDrop is available. Share a small, nonprivate TXT file using the Apple device’s system AirDrop picker and select **PaperDrop**.
3. Check the offer on the Kindle. Tap **Accept**, or choose **Keep both** or **Replace existing** when a collision allows it. **Keep both** saves the incoming copy with an available numbered suffix.
4. Wait for the saved filename. The default destination is `/mnt/us/documents`. Tap **EXIT**, let the Kindle interface return, and then reconnect USB if you want to inspect or verify the file.

The Kindle’s ordinary Wi-Fi connection is paused for the session. Use **Launch PaperDrop** for routine receiving. **Receive for 120 seconds** is a diagnostic action that automatically accepts eligible offers. [Security model](../SECURITY.md) · [Receiver settings](containerless-kindle-build.md#configure-the-receiver)

## Recover after an interruption

An interrupted transfer needs to be sent again. Let PaperDrop and its radio watchdog finish cleanup before relaunching. If PaperDrop reports a blocked radio session, run **PaperDrop → Recover interrupted receive** in KUAL. It can clear a helper-only leftover state when the connection manager is running normally and no PaperDrop monitor interface, TUN, or lock remains. A refused recovery or persistent marker means the state needs inspection. Leave the marker in place and use **Show status** or fetch the run report over USB. **Check capabilities** runs read-only checks and records target, driver, destination, privilege, recovery, and TLS status. [Fetch a report](containerless-kindle-build.md#roll-back-recover-or-fetch-a-report) · [Recovery implementation](../radio/src/session.rs)

While PaperDrop is stopped, check the destination for stale hidden `.paperdrop-*` directories after abrupt termination. Before removing one, confirm the directory belongs to the interrupted run and check for a replacement backup you may need.

## Uninstall

Exit PaperDrop and resolve any pending radio recovery before removing its launcher. Connect the correct Kindle and remove `/extensions/paperdrop` using an MTP file manager. Reports and local identity are kept separately in `/paperdrop` on the Kindle’s USB-visible storage. Remove that directory only after retaining any reports you need and confirming it has no pending recovery marker. Received files remain in the configured destination.
