# PaperDrop demo

## Offline UI previews

These are rendered samples of the PaperDrop interface. They use injected app states and sample filenames. They show the on-Kindle UI flow independently of the radio session.

| Incoming offer | Taking a transfer | File saved |
| --- | --- | --- |
| ![Incoming transfer prompt with Decline and Accept](media/incoming-offer.png) | ![Transfer screen showing a progress bar at 47 percent](media/transfer-progress.png) | ![Completion screen showing the saved file name](media/transfer-complete.png) |

[Duplicate filename prompt](media/duplicate-resolution.png) · [Regenerate the previews](containerless-kindle-build.md#offline-ui-previews)

## Record a real transfer

Capture a continuous **15–30 second** clip on the supported PW6 and a nearby Apple sender. Use a neutral sender name, a plain receiver name, and a disposable file large enough to show progress. Frame both devices throughout the clip.

1. Show PaperDrop available on the Kindle and open the Apple device’s standard AirDrop picker.
2. Show **PaperDrop** appearing in the picker and select it.
3. Show the incoming offer on the Kindle and tap **Accept**.
4. Capture transfer progress and the saved filename before stopping the clip.

Verify the saved file against the original. Record the sender model, OS version, and AirDrop and radio settings for the compatibility report. Before publishing, review all frames for contact names, serial numbers, notifications, and private filenames. A separate clip can show a second send and **Keep both**. Store public, reviewed media under `docs/media/`.
