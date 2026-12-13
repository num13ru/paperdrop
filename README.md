# PaperDrop

PaperDrop is a native AirDrop receiver for a jailbroken Kindle Paperwhite (12th generation, PW6). It targets firmware **5.17.1.0.4** with KUAL and the stock Wi-Fi driver.

## Receive files

1. Install PaperDrop, then unplug the Kindle from USB. [Build and deploy guide](docs/containerless-kindle-build.md)
2. Open **PaperDrop → Launch PaperDrop** in KUAL.
3. On the sending device, select **PaperDrop** in AirDrop. Review the offer on the Kindle and choose how to proceed.
4. Find received files in `/mnt/us/documents` by default. Tap **EXIT** when finished to return to the Kindle interface.

PaperDrop handles one transfer at a time and shows progress as data reaches staging. When a filename is already taken, **Keep both** gives the incoming file a numbered suffix. **Replace existing** is available for eligible files and replaces them after the upload validates.

## Diagnostics and configuration

KUAL also offers **Check capabilities**, **Receive for 120 seconds**, **Recover interrupted receive**, and **Show status**. The timed diagnostic receiver automatically accepts eligible offers and keeps both copies when filenames collide.

| Command | Purpose |
| --- | --- |
| `paperdrop --version` | Print the application version |
| `paperdrop capabilities` | Show available radio operations and the pinned Owly revision |
| `paperdrop doctor` | Check the device, driver, privileges, destination, recovery state, and TLS |
| `paperdrop --config FILE app` | Open the interactive receiver |
| `paperdrop --config FILE receive` | Run the timed diagnostic receiver |
| `paperdrop preview [DIRECTORY]` | Render offline PGM previews on the host |

Change the receiver name, destination, or limits through the [Kindle configuration file](docs/containerless-kindle-build.md#configure-the-receiver).

## Credits

- **Owly** supplies the AWDL and AirDrop protocol implementation. PaperDrop vendors its AirDrop crate with an ARMv7 portability patch. [Owly](https://github.com/t4t5/owly) · [Snapshot and patch](vendor/owly-airdrop/UPSTREAM.md)
- **KoDrop** is the basis for the ported radio backend and firmware-matched kernel helpers. Its session and recovery design informed the Rust implementation. [KoDrop](https://github.com/hmcneill46/kodrop.koplugin) · [Port provenance](native/UPSTREAM.md)
- **PaperPad** provided the device evidence for the fullscreen X11 window that keeps Kindle shelf redraws off the PaperDrop screen. **PaperDrop Probe** provided early hardware and driver findings. [PaperPad](https://github.com/num13ru/paperpad) · [PaperDrop Probe](https://github.com/num13ru/paperdrop-probe)
- **OWL** and **OpenDrop** were reference implementations for AWDL and AirDrop. [OWL](https://github.com/seemoo-lab/owl) · [OpenDrop](https://github.com/seemoo-lab/opendrop)
- **KUAL** launches PaperDrop on the Kindle, and **mtp-rs** transfers files over USB. [KUAL](https://wiki.mobileread.com/wiki/Kindle_Unified_Application_Launcher) · [mtp-rs CLI](https://crates.io/crates/mtp-rs-cli)
- **Inter** and **IBM Plex Mono** are the bundled UI fonts. [Inter](https://github.com/rsms/inter) · [IBM Plex](https://github.com/IBM/plex) · [Font sources](assets/fonts/SOURCES.md)

## License

PaperDrop’s original userspace code and documentation are MIT-licensed. [MIT license](LICENSE)

The kernel helpers are GPL-2.0-only. The KoDrop-derived userspace code and vendored Owly retain their MIT notices. The bundled fonts are under the SIL Open Font License 1.1. [Kernel helpers](licenses/kernel-modules-GPL-2.0.txt) · [KoDrop backend](licenses/kodrop-backend-MIT.txt) · [Owly](vendor/owly-airdrop/LICENSE) · [Inter](assets/fonts/LICENSE-Inter.txt) · [IBM Plex](assets/fonts/LICENSE-IBM-Plex.txt)
