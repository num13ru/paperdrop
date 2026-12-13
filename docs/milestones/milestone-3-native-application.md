# Milestone 3: native application status

**Implementation and offline validation complete; Kindle UI acceptance pending.** No new full-screen or radio-changing Milestone 3 hardware test has been approved or executed. This page does not claim successful touch, E-Ink, power-transition, or graphical AirDrop behavior on the device.

## Implemented scope

- A dedicated `kindle-ui` crate isolates the Linux ABI boundary. It validates the runtime Gray8 framebuffer geometry, captures an initial snapshot, submits bounded PW6 HWTCON GC16/DU updates, waits for markers, and restores the snapshot idempotently.
- Direct Type-B touchscreen selection requires exactly one device. Slot-zero contacts use display-coordinate normalization, an exclusive evdev grab, cancellation, and stale-contact invalidation.
- Bundled fonts and OpenType shaping avoid system-font and markup dependencies. Untrusted control characters are rendered as spaces, and long text is wrapped and clipped.
- The explicit application model covers Starting, PreparingRadio, Discoverable, IncomingTransfer, Receiving, Finalizing, Completed, TransferFailed, Stopping, FatalError, and Exited.
- Accept and Decline require matched press/release contacts and carry a connection-scoped request ID. The diagnostic CLI retains its existing automatic acceptance through the same receiver implementation.
- Only one controlled transfer is active. Concurrent requests are declined and recorded in diagnostics.
- Progress counts uncompressed bytes only after successful staging writes. Offered uncompressed sizes determine the expected total; unknown totals use an indeterminate display.
- Finalizing is distinct from publication completion. EXIT during reception requests bounded cancellation, while EXIT during finalization waits for the publication boundary rather than aborting it.
- A separate Tokio worker owns native preparation, radio, receiver, and filesystem operations. The calling thread exclusively owns display and touch. Eventfd wakes the UI after channel publication.
- State transitions use full GC16 updates. Idle animation and coalesced progress use bounded partial DU regions. While PaperDrop owns the display, it compares the visible Gray8 framebuffer to its last frame once per second and reasserts the full UI if another writer changed it. PaperPad's earlier shelf issue was resolved with X11 window clipping. The PaperDrop check covers stock UI writes visible in its framebuffer mapping. [PaperPad hardware evidence](https://github.com/num13ru/paperpad/blob/6e19eab8c21615f1aa2b792f81ab39aaf663b312/docs/archive/mxcfb-device-evidence.md#backgroundless-inputoutput-occlusion-trial-2026-11-13)
- The interactive receiver pauses its 15-minute default idle countdown from acceptance through finalization. `NativeSession` renews 30-second RX, TX, and channel leases while the receiver worker is healthy and updates the independent recovery deadline after successful renewal. SIGINT/SIGTERM become EXIT requests. Kindle power observation can initiate shutdown and hand the display back to firmware.
- KUAL includes **Launch PaperDrop** alongside diagnostics, timed receive, recovery, and status.

## Offline evidence

| Environment | Exercised | Result |
| --- | --- | --- |
| macOS host | Formatting, strict workspace Clippy, all workspace tests | Passed: kindle-ui 8, Owly 80, PaperDrop 26 library plus 7 integration, radio 17 |
| Linux container | Strict workspace Clippy, all workspace tests, Linux display/input/wait/channel/session code | Passed: kindle-ui 18, Owly 80, PaperDrop 26 library plus 7 integration, radio 24 |
| ARMv7 musl | Strict Clippy, release build, ELF validation | Passed: statically linked little-endian ARMv7/AAPCS VFP executable |
| Offline UI | Eleven injected application states rendered to bounded PGM files and contact-sheet review | Passed on host only |
| Shell and package metadata | ShellCheck for deployment/launcher/status; KUAL JSON parsing | Passed |

The controlled receiver TCP/TLS test demonstrates that no Ask response is sent before explicit acceptance, then completes a real archive upload through PaperDrop storage. Other tests cover actual staged-byte progress, publication names and totals, cancellation cleanup, invalid names, collisions, and malformed or oversized archives.

Release binary SHA-256 at this checkpoint: `2b4916d13485873560c33f436891d11ad334f543c79553ef627ad66e676428b8`.

The firmware-matched helpers were not rebuilt or redesigned. Their retained hashes are:

- RX: `ab4ce79ee6d5a000dbe4098a6064eeb6a66f594cc6aac2caf6121373856cbc5c`
- TX: `1004b520cef8884503bf855f832724821df06cb40b02ca9fe65ea7f11fa193c3`

The previously installed diagnostic application's recorded SHA-256 is `c91a5aa777de471749290c90e1b1c6df487f40ea3e997fc09c0edfe04203b3b6`. The update path leaves that `paperdrop` diagnostic slot untouched.

## Deployment and rollback

For an existing installation:

```sh
nix develop path:. -c bash scripts/deploy.sh update "$kindle_usb_location"
nix develop path:. -c bash scripts/deploy.sh rollback "$kindle_usb_location"
```

Update verifies the current UI checksum or uses the verified diagnostic pair to bootstrap the UI slot. It retains a verified copy at `paperdrop.app.previous`, uploads the checksum and binary with MTP verification, and reads back the active pair. It updates changed launcher and menu files after verifying the active UI. The diagnostic `paperdrop` binary stays in its original slot.

Rollback verifies `paperdrop.app.previous`, saves the active UI as `paperdrop.app.rolled-back` when its checksum is valid, and restores and verifies the previous pair. It can recover an incomplete activation using the retained pair.

## Hardware acceptance boundary

The first approved run should be bounded and staged:

1. Update through MTP and record the installed hashes; confirm the diagnostic binary remains unchanged.
2. Launch from KUAL, verify runtime framebuffer geometry and touch-device selection in the report, then EXIT without a transfer.
3. Confirm original-screen restoration, touch release, Wi-Fi restoration, sleep-property restoration, session-lock removal, and no orphan helper/interface resources.
4. Repeat with Decline, then Accept of a known TXT fixture and content/SHA verification.
5. Use a sufficiently large fixture to observe actual progress; complete two sequential transfers.
6. Exercise sender withdrawal, EXIT while awaiting acceptance, and confirmed cancellation during reception.
7. If safe and explicitly included in the approval, exercise a power-button transition and rollback.

The existing PW6 target remains the only supported platform. iPhone/iOS compatibility is not claimed without a separate test. MTP update and rollback commands are not themselves evidence of successful device execution.

## Source checkpoints

- `e6dc137`: Milestone 3 specification
- `0249f9c`: native display, fonts, touch, and wait primitives
- `def11f4`: application state machine and offline previews
- `baa241b`: actual receiver progress and publication details
- `aada793`: controlled Accept/Decline/Cancel policy
- `f548daf`: native UI and receiver worker integration
- `b6dc66d` and `e2ccf9c`: KUAL launch, update, rollback, and first-update bootstrap
