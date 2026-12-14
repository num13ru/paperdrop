# Compatibility and limits

| Component | Configuration or scope | Status | Evidence |
| --- | --- | --- | --- |
| Kindle | Kindle Paperwhite (12th generation, PW6), firmware **5.17.1.0.4**, kernel `5.15.41-lab126`, ARMv7 hard-float | **Tested** | KUAL diagnostic reception of TXT and EPUB, with received content checks and normal radio cleanup. [Hardware results](milestones/milestone-2b-results.md) |
| Wi-Fi driver and helpers | Stock `wlan_drv_gen4m` with the two exact-match PaperDrop helpers | **Tested** | Target driver and helper digests recorded in the [hardware results](milestones/milestone-2b-results.md) and [target profile](../native/pw6-5.17.1.0.4/profile.md). |
| Other firmware, models, or replacement drivers | Outside the matching PW6 profile | **Unsupported** | Radio preflight requires the target identity. A firmware or driver mismatch requires a separate port, even on a PW6. [Target checks](../src/radio.rs) · [Helper checks](../radio/src/session.rs) |
| Jailbreak and KUAL | Jailbroken PW6 with working KUAL and a privileged launcher | **Tested** | Installed and exercised from KUAL. Exact jailbreak method and KUAL version are **Unknown** in the public acceptance record. [Milestone 1](milestones/milestone-1-results.md) · [Milestone 2B](milestones/milestone-2b-results.md) |
| KOReader | Standalone application launched through KUAL | **No dependency** | The launcher runs PaperDrop directly. Whether the test Kindle also had KOReader installed is **Unknown**. [Launcher](../kindle-extension/paperdrop/bin/run.sh) |
| Standalone interactive app | PW6 **5.17.1.0.4** | **Tested** for the reported X11 shelf repaint fix. **Untested** in the recorded end-to-end interactive acceptance matrix. | [Native application status](milestones/milestone-3-native-application.md) |
| Apple AirDrop sender | Built-in picker, model and OS version **Unknown** for successful runs | **Tested** for diagnostic TXT and EPUB reception | [Diagnostic acceptance evidence](milestones/milestone-2b-results.md#target-hardware-evidence) |
| macOS | Exact Mac model and tested macOS version **Unknown** for successful runs | **Unknown** as a versioned compatibility claim | Public acceptance results omit sender inventory. |
| iPhone, iPad, iOS, iPadOS | No versioned acceptance recorded | **Untested** | [Remaining hardware acceptance](milestones/milestone-3-native-application.md#hardware-acceptance-boundary) |

These are historical device results. The tested timed receiver refused existing names. The current **Keep both** and **Replace existing** paths have automated coverage. The acceptance record leaves device-side collision resolution open. [Timed receiver results](milestones/milestone-2b-results.md) · [Receiver tests](../tests/receiver.rs)

## Network and sender requirements

| Requirement | What PaperDrop uses | Evidence and open checks |
| --- | --- | --- |
| Shared Wi-Fi network | Keep sender Wi-Fi enabled. The peer link uses AWDL and scoped IPv6. The Kindle disconnects from its normal access point for the session. | The implementation requires no shared access point. Independent trials under varied sender association states are **Untested**. |
| Internet access | The receiver binds and advertises on the AWDL interface. PaperDrop has no Internet service dependency during reception. | A fully offline sender trial is **Untested** in the public record. |
| Bluetooth | PaperDrop’s receiver uses Wi-Fi/AWDL and mDNS. Keep Bluetooth enabled on the Apple device for the first trial. | Sender requirements with Bluetooth disabled are **Unknown**. No PaperDrop BLE receiver path is used. |
| AirDrop visibility | Send from the built-in AirDrop picker while PaperDrop says it is available. PaperDrop advertises a local receiver and does not implement Apple contact authentication. | The sender’s discovery setting in successful runs is **Unknown**. Contacts Only interoperability is **Untested**. Record any visibility setting used during acceptance. |
| Sender-side software | Apple’s system AirDrop picker. | The recorded workflow used native AirDrop. No PaperDrop companion is required. |

[Radio startup and restoration](../radio/src/session.rs) · [Scoped receiver and advertisement](../src/receiver.rs) · [Historical interoperability evidence](milestones/milestone-2b-results.md)

## Transfer limits

- **Receive only.** PaperDrop processes one active transfer at a time. An accepted offer may contain several flat regular files. Folders, nested paths, and URL-only transfers are outside the receiver’s supported types.
- **Size and space.** The default total is 256 MiB of uncompressed data per transfer. The receiver separately bounds the encoded upload body. The configured destination must exist and be writable. Allow space for data staged beside the destination, temporary replacement backups, and destination copies on filesystems that need the exclusive-create fallback.
- **Sessions.** The interactive app defaults to 15 minutes of discovery and offer time, with the timer paused during an accepted transfer and finalization. The diagnostic window defaults to 120 seconds. An interrupted upload must be sent again. Incomplete radio cleanup can block a new session until recovery.
- **Kindle library.** A verified receive establishes that the file arrived in the destination directory. The firmware’s library indexing and ability to open a document depend on its format and are separate from transport.

[Configuration](containerless-kindle-build.md#configure-the-receiver) · [Interrupted-session recovery](installation.md#recover-after-an-interruption) · [Architecture](architecture.md)
