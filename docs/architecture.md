# PaperDrop architecture

On the Kindle, [KUAL’s PaperDrop menu](../kindle-extension/paperdrop/menu.json) runs [a shell launcher](../kindle-extension/paperdrop/bin/run.sh) that checks the selected binary’s SHA-256 and starts `paperdrop.app --config FILE app` with the bundled configuration path. The launcher writes the run status and report under `/mnt/us/paperdrop`. [CLI entry point](../src/main.rs)

The [native app](../src/native.rs) owns a fullscreen, backgroundless X11 cover on the Kindle’s stock display. The cover prevents the shelf from repainting over PaperDrop. PaperDrop draws through the grayscale framebuffer and submits E Ink updates using HWTCON. It grabs a single compatible evdev touchscreen and translates Type-B touch events into app actions. The display loop observes Kindle power and X11 window state. A separate worker owns radio, networking, transfer handling, and publication. [X11](../kindle-ui/src/window.rs) · [Display](../kindle-ui/src/display.rs) · [Input](../kindle-ui/src/input.rs)

```mermaid
flowchart LR
    KUAL["KUAL and checksum launcher"] --> App["PaperDrop app and worker"]
    App <--> UI["kindle-ui: X11 cover, framebuffer, HWTCON, touch"]
    App --> Rx["PaperDrop receiver: offers, TLS connections, upload events"]
    Rx --> Owly["Owly AirDrop: mDNS, HTTP, plist, archive parsing"]
    Rx --> Store["PaperDrop storage: stage, validate, publish"]
    Rx <--> Tun["paperdrop0: scoped IPv6 TUN"]
    Owly <--> Tun
    Tun <--> Awdl["Owly AWDL: peer sync and IPv6 transport"]
    Awdl <--> Radio["KoDrop-derived radio backend"]
    App --> Session["Native session and recovery watchdog"]
    Session --> Radio
    Radio <--> Driver["Stock wlan_drv_gen4m: monitor Data RX, management TX"]
    Radio <--> Helpers["Firmware-matched helpers: Action RX, Data TX"]
    Helpers <--> Driver
    Driver <-->|AWDL over radio| Apple["Apple AirDrop sender"]
```

## AirDrop, AWDL, and the stock driver

- **AirDrop** is the application protocol. PaperDrop advertises an `_airdrop._tcp` service over the scoped IPv6 link, serves HTTP over TLS, and uses the vendored Owly parsing and archive code. PaperDrop supplies offer policy, progress, and storage. [Receiver](../src/receiver.rs) · [Owly snapshot](../vendor/owly-airdrop/UPSTREAM.md)
- **AWDL** supplies the peer link underneath AirDrop. The pinned `owly-awdl` driver loop exchanges synchronization frames and transports IPv6 packets between `paperdrop0` and the bounded radio backend. File reception requires bidirectional wireless traffic. [Transport setup](../src/radio.rs) · [Radio contract](architecture/radio-contract.md)
- **Driver integration** uses the installed `wlan_drv_gen4m` driver and the exact-match RX and TX kernel helpers. The backend uses monitor Data RX, helper-assisted vendor Action RX, management TX, and helper-assisted Data TX. It holds a bounded remain-on-channel session on channel 44. During setup, PaperDrop pauses `wifid` and disconnects `wlan0` from its usual Wi-Fi network. Cleanup attempts to restore the prior radio, connection manager, and power state. [Native session](../radio/src/session.rs) · [Radio backend](../radio/src/linux_lab.rs) · [Driver profile](../native/pw6-5.17.1.0.4/profile.md)

## Transfer and cleanup

```mermaid
flowchart TD
    Start["KUAL verifies and starts PaperDrop"] --> Radio["Check target and recovery state, then initialize radio"]
    Radio -->|Ready| Discovery["Advertise on AWDL and listen for offers"]
    Radio -->|Startup failure| Stop["Stop receiver and restore session state"]
    Discovery --> Offer["Incoming offer and destination checks"]
    Offer --> Decision{"Eligible and accepted?"}
    Decision -->|Decline, invalid, or withdrawn| Discovery
    Decision -->|User accepts, or eligible diagnostic offer| Stage["Receive into destination-side staging"]
    Stage --> Validate{"Upload validation succeeds?"}
    Validate -->|Yes| Commit["Publish files using selected collision policy"]
    Validate -->|No or interrupted| Discard["Discard staged files and report failure"]
    Commit -->|Complete| Discovery
    Commit -->|Publication error| Discard
    Discard --> Discovery
    Discovery -->|Exit or session timeout| Stop
    Stage -->|Confirmed exit| Stop
    Commit -->|Exit waits for finalization| Stop
    Stop -->|Clean| Done["Release resources and return to Kindle"]
    Stop -->|Incomplete cleanup| Recovery["Watchdog or supported KUAL recovery"]
    Radio -.->|Process lost or lease expires| Recovery
```

Only one offer or upload owns the active transfer. After acceptance, PaperDrop streams flat regular files into a hidden directory at the destination and checks names, archive structure, and size before publishing. **Keep both** uses available numbered names for collisions and no-replace publication. On filesystems without no-replace rename, it uses an exclusive destination create and copies the staged data. **Replace existing** waits for the full valid upload, rechecks eligible files, and uses backups during replacement. A publication failure can leave some newly created files in place. [Receiver policy](../src/receiver.rs) · [Staging and publication](../src/storage.rs)

Normal shutdown stops the receiver and radio worker, releases touch, and hands the display back to the Kindle. Bounded radio leases and an independent watchdog cover an interrupted session. Remaining radio state can block startup. The KUAL recovery action handles a specific helper-only leftover state. Review the report if recovery refuses to proceed. [Recovery instructions](installation.md#recover-after-an-interruption) · [Watchdog and preflight](../radio/src/session.rs)
