# PaperDrop — Milestone 3: Native Kindle Application Experience

## 1. Objective

Transform the verified PaperDrop AirDrop MVP into a standalone, touch-enabled, native E-Ink application for Kindle PW6.

The intended experience:

1. Launch PaperDrop from KUAL.
2. PaperDrop prepares the wireless receiver.
3. Kindle becomes discoverable through native Apple AirDrop.
4. Kindle remains awake while PaperDrop is active.
5. The user sees a simple idle animation while waiting.
6. Incoming transfers are presented with Accept and Decline controls.
7. Actual transfer progress is displayed.
8. Completed files are saved under `/mnt/us/documents/`.
9. The application returns to its discoverable state.
10. EXIT gracefully stops the complete session and returns control to Kindle.

The application must operate independently of KOReader, KTerm, PaperSpoon, desktop companions and infrastructure access points.

## 2. Starting Point

Repository:

https://github.com/num13ru/paperdrop

Use the successful Milestone 2B hardware acceptance results dated 2026-12-13 as the working baseline.

Native AirDrop reception from macOS has already been demonstrated on PW6 firmware 5.17.1.0.4, including successful file integrity verification.

Preserve the working:

- KODrop-derived radio backend.
- Firmware-matched RX/TX helpers.
- Owly integration.
- Radio session lifecycle.
- File reception and storage.
- Recovery mechanisms.
- ARMv7 build environment.
- Nix tooling.
- MTP deployment workflow.
- KUAL extension.

Do not reopen hardware feasibility research.

This milestone is about application development and usability.

Review the current checkout rather than assuming that older README or ROADMAP descriptions reflect the latest implementation.

## 3. Reference Project — PaperPad

See the [PaperPad reference project](https://github.com/num13ru/paperpad).

Reuse relevant, proven Kindle-side implementation components:

- MXCFB display backend.
- Framebuffer access.
- OpenType font rendering.
- Touch input through evdev.
- Touch coordinate transformation.
- Dirty-region tracking.
- E-Ink waveform selection.
- Full-screen application lifecycle.
- EXIT button handling.
- Touch device release.
- Launch-screen restoration.

Inspect actual interfaces and applicable licenses before reusing code.

Do not import PaperPad's remote framebuffer transport, PaperSpoon, networking protocol, or desktop rendering architecture.

PaperDrop renders its own UI locally on Kindle.

Do not create a shared UI framework or additional repository unless a concrete implementation dependency requires it.

## 4. Application Architecture

Maintain a clear separation between:

- Native application UI.
- Application state.
- User input.
- Receiver lifecycle.
- Transfer events.
- Power management.
- Radio session management.
- File storage.
- Display rendering.

Use the existing project architecture wherever possible.

Suggested logical structure:

```text
PaperDrop application
├── Application state
├── UI rendering
│   ├── MXCFB backend
│   ├── Text and icons
│   ├── Dirty regions
│   └── Animation
├── Touch input
├── Receiver controller
│   ├── Owly integration
│   ├── Transfer events
│   └── Acceptance and cancellation
├── Power management
└── Session lifecycle and recovery
```

Keep wireless operations independent of display refreshes.

Do not run blocking radio initialization, file reception, or cleanup operations on the UI event loop.

The UI must remain responsive when:

- Radio initialization is slow.
- No Apple device is available.
- A transfer is active.
- A sender disconnects.
- A transfer fails.
- EXIT has initiated shutdown.

Avoid duplicating the existing receiver implementation.

Preserve the existing CLI as a diagnostic and regression-testing interface.

## 5. Application State Machine

Implement a small, explicit application state model.

Suggested states:

| State | Description |
| --- | --- |
| Starting | Preparing display, input and application resources |
| PreparingRadio | Initializing the existing wireless session |
| Discoverable | Ready to receive AirDrop requests |
| IncomingTransfer | Waiting for user acceptance |
| Receiving | File transfer is active |
| Finalizing | Validating and publishing received files |
| Completed | Transfer completed successfully |
| TransferFailed | Transfer failed without terminating the application |
| Stopping | Graceful shutdown is in progress |
| FatalError | Receiver or session cannot continue |
| Exited | All required resources have been released |

Typical lifecycle:

```text
Starting
    |
PreparingRadio
    |
Discoverable <-----------------+
    |                          |
IncomingTransfer               |
    |                          |
Receiving                      |
    |                          |
Finalizing                     |
    |                          |
Completed ---------------------+
```

Declined transfers return to Discoverable.

Recoverable transfer failures return to Discoverable after displaying an appropriate error.

EXIT must be available from every interactive application state.

Any active state can transition to Stopping.

Do not report Discoverable until the receiver backend confirms readiness.

Do not report Completed until file publication succeeds.

## 6. Native E-Ink UI

Implement a minimal full-screen portrait interface.

Determine the actual drawable display geometry from the existing Kindle backend.

Do not hardcode a resolution based solely on previous PaperPad experiments.

### Visual style

- Monochrome.
- White background.
- Black text.
- High contrast.
- Simple geometric icons.
- Generous whitespace.
- Minimal visual hierarchy.
- No gradients.
- No shadows.
- No desktop-style window decorations.

Use existing OpenType rendering code where appropriate.

Support long filenames and device names through wrapping or truncation.

Do not render untrusted metadata as markup.

### Persistent header

Display:

- PaperDrop application name.
- Battery level, if available through a verified read-only interface.
- Current application status where appropriate.

Battery and time information are optional and must not block the core experience.

### Persistent footer

Display a large EXIT button.

The button must remain visible and actionable during:

- Startup.
- Discoverable state.
- Incoming transfer.
- Active reception.
- File finalization.
- Recoverable errors.

Use the existing touch handling approach from PaperPad.

Do not rely on terminal input for normal application interaction.

## 7. Prevent Automatic Sleep

PaperDrop must prevent automatic Kindle sleep while an explicitly started AirDrop session is active.

Inspect the existing KODrop-derived session implementation before adding new power management code.

Determine whether the working backend already acquires a wake lock or temporarily modifies Kindle power-management state.

Reuse the existing mechanism if it satisfies the application lifecycle requirements.

### Requirements

- Acquire temporary sleep inhibition when starting the application session.
- Keep Kindle awake while preparing the receiver.
- Keep Kindle awake while waiting for transfers.
- Keep Kindle awake while receiving files.
- Keep Kindle awake during finalization and cleanup.
- Release sleep inhibition during graceful exit.
- Restore the previous power-management state.
- Release or restore it after recoverable startup failures.

Preserve existing radio-session leases and recovery protections.

Sleep inhibition must not imply unlimited background discoverability.

If a session lease expires, stop the receiver and restore normal power behavior.

Do not permanently disable Kindle sleep.

Do not modify persistent system configuration.

Do not simulate repeated touch events merely to reset the idle timer.

Do not assume that animation or framebuffer refreshes prevent system suspend.

### Physical power button

Do not interfere with forced device restart.

If the physical power button requests sleep and the platform permits observing that transition, initiate graceful session shutdown where possible.

Distinguish automatic idle sleep inhibition from explicit user-requested power actions.

### Failure handling

Account for:

- Application startup failure.
- Receiver startup failure.
- Normal exit.
- SIGINT and SIGTERM.
- Unexpected process termination.
- Expired session lease.
- Device suspend.
- Application crash.

Reuse independent session recovery mechanisms where possible.

Do not claim guaranteed cleanup after SIGKILL, kernel failure, or sudden power loss.

## 8. Idle Screen and Animation

When the receiver becomes discoverable, display:

- PaperDrop receiver name.
- Ready to receive.
- Select PaperDrop in AirDrop.
- A simple animated discovery indicator.
- EXIT.

### Animation concept

Use a small AirDrop-inspired concentric ring indicator.

Suggested behavior:

- Three concentric rings.
- One active ring per animation frame.
- A repeating outward pulse.
- Four to six pre-rendered or cheaply rendered frames.
- Monochrome pixels only.

The animation is decorative.

It must not imply that actual AWDL peers have been discovered unless that information is available from the receiver.

### E-Ink animation requirements

Start with a conservative refresh rate of approximately 1–2 FPS.

Measure actual behavior on PW6 before increasing it.

- Update only the animation's dirty region.
- Do not refresh the entire screen for each animation frame.
- Prefer an appropriate fast monochrome waveform.
- Reuse existing PaperPad waveform selection.
- Avoid unnecessary framebuffer writes.
- Avoid overlapping display updates.
- Stop animation immediately when leaving Discoverable.
- Periodically clean the animation region if ghosting becomes visible.

Do not use continuous GC16 full-screen refreshes for animation.

The receiver and its timing-sensitive radio operations must not depend on animation scheduling.

If display rendering becomes slow, drop animation frames rather than delaying receiver operations.

## 9. Incoming Transfer Dialog

Replace terminal-based acceptance with touch interaction.

Display available metadata:

- Sender display name.
- Filename.
- Number of files.
- Total size, if known.
- Accept.
- Decline.
- EXIT.

Example:

```text
Incoming AirDrop

From: MacBook

Neuromancer.pdf
10.0 MB

[ DECLINE ]     [ ACCEPT ]

           [ EXIT ]
```

Use the existing Owly acceptance mechanism.

Requirements:

- Explicit acceptance by default.
- No silent automatic acceptance.
- A bounded confirmation timeout.
- Decline requests that expire.
- Handle sender cancellation while awaiting acceptance.
- Handle unavailable metadata.
- Prevent duplicate responses to the same request.
- Ignore stale touch events from previous dialogs.

EXIT while awaiting acceptance must decline or cancel the pending request before shutting down.

Do not treat sender-provided display names as authenticated identities.

For this milestone, support one active incoming transfer at a time.

Reject or explicitly report concurrent requests according to the existing receiver capabilities.

## 10. Receive Progress Bar

Implement actual receive progress reporting.

First inspect the pinned Owly implementation and PaperDrop's current integration.

Identify:

- Incoming HTTP request body processing.
- Archive streaming.
- Available content length.
- File extraction events.
- Bytes received.
- Bytes written.
- Transfer completion events.
- Validation and publication stages.

Reuse existing progress events if available.

If they are absent, introduce the smallest necessary instrumentation in the existing vendored integration.

Do not implement progress by estimating transfer speed from elapsed time.

Do not use artificial percentages.

### Progress event model

Provide equivalent information to:

```text
TransferStarted
TransferProgress
TransferFinalizing
TransferCompleted
TransferFailed
TransferCancelled
```

Progress information should include, where available:

- Transfer identifier.
- Current filename.
- File index.
- Total file count.
- Received bytes.
- Expected bytes.
- Current transfer phase.
- Elapsed time.

Keep progress reporting non-blocking and inexpensive.

### Determinate progress

When a valid total byte count is available in the same measurement domain as received bytes:

```text
progress = received_bytes / expected_bytes
```

Display:

- Horizontal progress bar.
- Percentage.
- Received bytes.
- Total expected bytes.
- Current filename.

Optional:

- Transfer speed.
- Estimated remaining time.

Only display speed and remaining time when they can be calculated from meaningful measurements.

### Indeterminate progress

If the transfer's total size is unknown, display:

- An animated indeterminate progress indicator.
- Received byte count.
- Receiving status.
- Current filename, when available.

Do not invent a total size.

Do not compare compressed archive bytes with uncompressed file sizes.

If the transport reaches its expected byte count while extraction or publication remains incomplete, transition to Finalizing.

Show transfer success only after successful storage.

### E-Ink rendering policy

- Coalesce frequent progress events.
- Refresh the progress area at approximately 2–4 Hz at most initially.
- Skip updates that do not change visible pixels or text.
- Update immediately for meaningful state transitions.
- Keep the rest of the screen unchanged.
- Prefer binary waveform updates for the progress bar.

Adjust refresh frequency based on hardware measurements.

Do not refresh the display for every received network chunk.

## 11. Transfer Completion

After successful publication, display:

- Received successfully.
- Filename or file count.
- Total received size.
- Destination.
- A simple confirmation icon.

Keep the completion screen visible briefly, then return to Discoverable.

Suggested default: three seconds.

The EXIT button remains actionable during the completion screen.

Retain a compact Last received section on the idle screen after the first successful transfer.

Support multiple sequential AirDrop transfers within one active application session.

Do not require restarting PaperDrop after every successful transfer.

Do not automatically open received files.

Do not implement document conversion or library management during this milestone.

## 12. Transfer Failure and Cancellation

Handle:

- Sender cancellation.
- Connection loss.
- Protocol errors.
- Transfer timeout.
- Invalid filenames.
- Destination collisions.
- Insufficient storage.
- Transfer size limit violations.
- Invalid archive content.
- Unexpected file publication failure.

Preserve the existing safe file reception behavior.

Remove incomplete staging files when safe.

Do not delete previously completed files.

Display a concise actionable error.

Return to Discoverable when the receiver remains healthy.

If the radio session is no longer usable, transition to FatalError and initiate appropriate cleanup.

Preserve diagnostic logs.

## 13. EXIT — Graceful Application Shutdown

EXIT is a primary product feature, not a cosmetic UI action.

It must terminate the entire PaperDrop session.

Stopping UI rendering alone is insufficient.

### EXIT while idle

- Stop accepting new incoming requests.
- Stop AirDrop discovery and advertising.
- Stop receiver listeners.
- Cancel receiver tasks.
- Stop monitor and radio activity.
- Release temporary networking resources.
- Restore normal Kindle Wi-Fi.
- Release application resources.
- Return to the Kindle interface.

### EXIT while awaiting acceptance

- Cancel or decline the pending request.
- Prevent further requests.
- Continue through normal shutdown.

### EXIT during reception

Display a small confirmation dialog:

```text
Exit PaperDrop?

The current transfer will be cancelled.

[ CONTINUE RECEIVING ]
[ CANCEL TRANSFER & EXIT ]
```

If cancellation is confirmed:

- Cancel the active transfer.
- Close its connection.
- Wait for bounded transfer cleanup.
- Remove incomplete staging files when safe.
- Preserve completed files.
- Continue through normal shutdown.

If publication is already in progress, respect the existing atomic publication boundary.

Do not interrupt a filesystem operation in a way that corrupts completed files.

### Shutdown screen

Display:

```text
Stopping PaperDrop...

Closing AirDrop session
Restoring Kindle Wi-Fi
```

Use actual lifecycle events where possible.

Do not display a successful restoration message until the relevant cleanup has completed.

### Resource cleanup

Verify release of all resources owned by PaperDrop:

- Active AirDrop requests.
- Receiver tasks.
- Listening sockets.
- mDNS advertisements.
- AWDL tasks.
- Channel operations.
- Vendor monitor state.
- RX/TX helper session resources.
- Temporary virtual interfaces.
- Temporary routes.
- Owned kernel modules, when applicable.
- Power-management inhibition.
- Exclusive touch input.
- Display resources.
- Session locks and recovery markers.

Do not unload or remove resources owned by another process or present before PaperDrop started.

Reuse the existing backend's validated cleanup order.

Do not duplicate radio cleanup across UI and backend components.

Shutdown must be idempotent.

Repeated EXIT taps must not initiate concurrent cleanup operations.

### Shutdown failure

If a required cleanup step fails:

- Preserve recovery information.
- Report the failed operation.
- Retain the independent recovery mechanism.
- Avoid reporting a clean exit.
- Do not blindly retry destructive operations.

The normal application path must not use a forced process kill.

## 14. Single Application Instance

Prevent concurrent PaperDrop sessions.

Acquire an exclusive application or session lock before activating wireless resources.

If another instance is already running:

- Do not load another set of helpers.
- Do not start another receiver.
- Do not modify the active radio session.
- Report that PaperDrop is already running.

Distinguish a live application lock from stale state left after a crash.

Reuse the existing recovery markers and session ownership mechanisms.

Do not remove stale recovery state without validating the device state.

## 15. Rendering and Event Loop

Use an event-driven application loop.

Relevant events:

- Touch input.
- Application state changes.
- Receiver readiness.
- Incoming transfer requests.
- Transfer progress.
- Transfer completion.
- Transfer failure.
- Animation ticks.
- Power-management events.
- Shutdown requests.
- Session expiration.

Avoid busy polling.

When the screen is static and no events are pending, the UI should perform no unnecessary rendering work.

Keep the latest progress state separately from the rendered state so multiple progress events can be coalesced.

Maintain one logical owner of display updates.

Ensure that network traffic, transfer processing and AWDL timing are not delayed by framebuffer refreshes.

## 16. KUAL Integration

Update the existing PaperDrop extension.

Suggested menu:

```text
PaperDrop
├── Launch PaperDrop
├── Check capabilities
└── Show last session status
```

Launch PaperDrop starts the native full-screen application.

No KTerm interaction should be required during normal operation.

The application must return to the original Kindle launcher or home interface after successful EXIT.

Retain diagnostic CLI entry points.

Reuse existing:

- Nix build workflow.
- ARMv7 cross-compilation.
- mtp-rs installation and update tooling.
- Artifact integrity verification.
- Firmware compatibility checks.
- KUAL extension structure.

Provide a rollback path to the previous verified PaperDrop installation.

Do not modify PaperPad or KOReader installations.

## 17. Host-Side UI Preview

Where practical, provide a lightweight development mode that renders application states without activating wireless hardware.

Reuse relevant PaperPad rendering or preview components if suitable.

Support previewing:

- Starting.
- Discoverable.
- Incoming transfer.
- Receiving at different percentages.
- Indeterminate receiving.
- Finalizing.
- Completed.
- Error.
- Shutdown.

Use injected application events for offline UI tests.

Do not build another general-purpose remote desktop or framebuffer streaming framework.

The preview mode is development tooling only.

## 18. Testing

### Host-side tests

Cover:

- Application state transitions.
- Touch hit testing.
- Accept and Decline handling.
- Duplicate touch events.
- Progress calculations.
- Unknown transfer sizes.
- Progress event coalescing.
- Multi-file metadata.
- Long filenames.
- Transfer failure handling.
- Exit during every application state.
- Repeated EXIT requests.
- Session expiration.
- Sleep-inhibition acquisition and release.
- Partial initialization cleanup.
- Single-instance enforcement.

Use mocks only for isolated application tests.

Do not report mocked device operations as hardware verification.

### Build validation

Run applicable project checks using the existing pinned development environment.

Verify:

- Formatting.
- Clippy.
- Unit tests.
- Integration tests.
- ARMv7 compilation.
- ELF compatibility.
- Packaged artifact integrity.

### Kindle display acceptance

Verify on the actual PW6:

- Correct full-screen layout.
- Readable typography.
- Correct touch coordinates.
- Responsive EXIT.
- Idle animation.
- Limited dirty-region refreshes.
- Acceptable ghosting.
- No unnecessary full-screen flashing.
- Correct restoration of the previous Kindle interface.

### Sleep acceptance

Verify that:

- Kindle remains awake beyond its normal automatic sleep interval while PaperDrop is active.
- Receiver discoverability remains functional during that interval.
- The UI animation is not the mechanism responsible for preventing suspend.
- Normal automatic sleep behavior is restored after EXIT.

Perform the test within an explicitly authorized bounded session.

Record the actual tested duration.

### AirDrop acceptance

Repeat the successful Milestone 2B transfer through the new graphical application.

Test:

1. Launch from KUAL.
2. Discover PaperDrop from native macOS AirDrop.
3. Receive an incoming transfer dialog.
4. Accept through the touchscreen.
5. Observe actual transfer progress.
6. Complete file publication.
7. Verify SHA-256.
8. Return to Discoverable.
9. Receive another file without restarting PaperDrop.
10. EXIT and verify actual Wi-Fi restoration.

Use a sufficiently large test file to observe meaningful intermediate progress.

Verify iPhone interoperability separately.

Do not claim iOS compatibility unless tested.

### Negative hardware acceptance

Test, with appropriate approval:

- Decline an incoming request.
- Sender cancels during reception.
- EXIT while discoverable.
- EXIT while awaiting acceptance.
- EXIT during reception.
- Recoverable transfer failure.
- Repeated launch and exit cycles.
- Normal Wi-Fi connectivity after shutdown.
- No orphaned monitor session or helper resources.

Record exact failures rather than silently ignoring them.

## 19. Documentation

Update:

- README.md
- ROADMAP.md
- KUAL usage instructions.
- `docs/milestones/milestone-3-native-application.md`

Document:

- Application architecture.
- UI states.
- Power-management behavior.
- EXIT semantics.
- Transfer progress measurement.
- Actual E-Ink refresh policy.
- Firmware compatibility.
- Hardware acceptance results.
- Known limitations.

Update outdated MVP status descriptions using the verified Milestone 2B results.

Keep documentation proportional to implementation.

## 20. Out of Scope

- New AWDL implementation.
- Kernel reverse engineering.
- Wireless driver replacement.
- New kernel helper functionality without a demonstrated defect.
- Firmware migration.
- Support for additional Kindle generations.
- Sending files from Kindle.
- Contacts Only support.
- Background daemon.
- Permanent sleep inhibition.
- Desktop companion application.
- General-purpose UI framework.
- Document conversion.
- File manager.
- Automatic document opening.
- Settings-heavy application design.

## 21. Definition of Done

Milestone 3 succeeds when:

- PaperDrop launches as a native graphical Kindle application from KUAL.
- The existing verified AirDrop backend remains functional.
- The interface renders locally through MXCFB.
- Touch input works reliably.
- Kindle remains awake during an active bounded session.
- Idle animation works without excessive ghosting or full-screen flashing.
- Incoming transfers can be accepted or declined through the touchscreen.
- Real transfer progress is displayed.
- Unknown-size transfers use an honest indeterminate indicator.
- Completed files are saved safely.
- Multiple sequential transfers work without application restart.
- EXIT remains accessible throughout the application.
- Active reception can be cancelled safely.
- Graceful exit stops discovery, reception and radio activity.
- Owned temporary resources are released.
- Original Kindle Wi-Fi and power-management behavior are restored.
- The user returns to the normal Kindle interface.
- Existing CLI diagnostics remain available.
- Native macOS AirDrop reception passes hardware regression testing.

## 22. Execution Strategy

Begin by inspecting the current PaperDrop application, the verified Milestone 2B backend and the reusable PaperPad display/input components.

Implement in this order:

1. Native MXCFB UI and touch input.
2. Application state machine.
3. Receiver lifecycle integration.
4. Graceful EXIT and cancellation.
5. Temporary sleep inhibition.
6. Incoming transfer confirmation.
7. Real transfer progress reporting.
8. Idle animation and dirty-region optimization.
9. KUAL integration.
10. Physical Kindle acceptance testing.

Prioritize lifecycle correctness before visual polish.

Do not redesign the working radio backend.

Do not create additional research milestones unless a concrete product-blocking defect requires investigation.

Perform implementation and offline tests without unnecessary approval requests.

Stop at explicit device-changing hardware test boundaries.

The goal is a small, reliable, standalone AirDrop application that can be used daily on Kindle PW6.
