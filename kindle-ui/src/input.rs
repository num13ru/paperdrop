//! Capability-selected Linux evdev Type-B touch input.
//!
//! Only slot zero is tracked. Press/release pairs use display coordinates,
//! while dropped synchronization and replacement contacts emit cancellation.

#![cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]

use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TouchEvent {
    Press(Point),
    Release(Point),
    Cancel,
}

const EV_SYN: u16 = 0x00;
const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0x00;
const SYN_DROPPED: u16 = 0x03;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct AxisRange {
    minimum: i32,
    maximum: i32,
}

impl AxisRange {
    fn new(minimum: i32, maximum: i32) -> Result<Self> {
        ensure!(
            minimum < maximum,
            "evdev axis range must increase: minimum={minimum} maximum={maximum}"
        );
        Ok(Self { minimum, maximum })
    }

    fn normalize(self, value: i32, extent: u16) -> u16 {
        let clamped = value.clamp(self.minimum, self.maximum);
        let offset = i64::from(clamped) - i64::from(self.minimum);
        let span = i64::from(self.maximum) - i64::from(self.minimum);
        let target_max = i64::from(extent - 1);
        let scaled = (offset * target_max + span / 2) / span;
        u16::try_from(scaled).expect("validated touchscreen extent")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TouchGeometry {
    x: AxisRange,
    y: AxisRange,
    width: u16,
    height: u16,
}

impl TouchGeometry {
    fn new(x: AxisRange, y: AxisRange, width: u16, height: u16) -> Result<Self> {
        ensure!(
            width != 0 && height != 0,
            "touchscreen extent must be nonzero"
        );
        ensure!(
            u32::from(width - 1) <= i16::MAX as u32 && u32::from(height - 1) <= i16::MAX as u32,
            "touchscreen extent exceeds signed coordinate range: {width}x{height}"
        );
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }

    fn normalize(self, raw_x: i32, raw_y: i32) -> Point {
        Point {
            x: self.x.normalize(raw_x, self.width),
            y: self.y.normalize(raw_y, self.height),
        }
    }
}

struct TypeBDecoder {
    geometry: TouchGeometry,
    current_slot: Option<u16>,
    tracking_id: Option<i32>,
    raw_x: Option<i32>,
    raw_y: Option<i32>,
    last_point: Option<Point>,
    press_emitted: bool,
    release_pending: bool,
    discard_until_report: bool,
}

impl TypeBDecoder {
    fn new(geometry: TouchGeometry) -> Self {
        Self {
            geometry,
            current_slot: Some(0),
            tracking_id: None,
            raw_x: None,
            raw_y: None,
            last_point: None,
            press_emitted: false,
            release_pending: false,
            discard_until_report: false,
        }
    }

    fn feed(&mut self, event_type: u16, code: u16, value: i32) -> Option<TouchEvent> {
        if self.discard_until_report {
            if event_type == EV_SYN && code == SYN_REPORT {
                self.discard_until_report = false;
            }
            return None;
        }
        if event_type == EV_SYN && code == SYN_DROPPED {
            return self.lose_sync();
        }
        match (event_type, code) {
            (EV_SYN, SYN_REPORT) => self.finish_report(),
            (EV_ABS, ABS_MT_SLOT) => self.select_slot(value),
            (EV_ABS, ABS_MT_TRACKING_ID) if self.current_slot == Some(0) => {
                self.update_tracking(value)
            }
            (EV_ABS, ABS_MT_POSITION_X) if self.current_slot == Some(0) => {
                self.raw_x = Some(value);
                None
            }
            (EV_ABS, ABS_MT_POSITION_Y) if self.current_slot == Some(0) => {
                self.raw_y = Some(value);
                None
            }
            _ => None,
        }
    }

    fn disconnect(&mut self) -> Option<TouchEvent> {
        let cancel = self.press_emitted;
        self.reset();
        cancel.then_some(TouchEvent::Cancel)
    }

    fn select_slot(&mut self, value: i32) -> Option<TouchEvent> {
        match u16::try_from(value) {
            Ok(slot) => {
                self.current_slot = Some(slot);
                None
            }
            Err(_) => self.lose_sync(),
        }
    }

    fn update_tracking(&mut self, value: i32) -> Option<TouchEvent> {
        match value {
            -1 => {
                if self.tracking_id.take().is_some() {
                    self.release_pending = true;
                }
                None
            }
            0.. => {
                if self.tracking_id == Some(value) {
                    return None;
                }
                let cancel = self.press_emitted;
                self.tracking_id = Some(value);
                self.raw_x = None;
                self.raw_y = None;
                self.last_point = None;
                self.press_emitted = false;
                self.release_pending = false;
                cancel.then_some(TouchEvent::Cancel)
            }
            _ => self.lose_sync(),
        }
    }

    fn finish_report(&mut self) -> Option<TouchEvent> {
        if self.release_pending {
            let release = if self.press_emitted {
                self.current_point()
                    .or(self.last_point)
                    .map(TouchEvent::Release)
                    .or(Some(TouchEvent::Cancel))
            } else {
                None
            };
            self.clear_primary_contact();
            return release;
        }
        self.tracking_id?;
        let point = self.current_point()?;
        self.last_point = Some(point);
        if self.press_emitted {
            return None;
        }
        self.press_emitted = true;
        Some(TouchEvent::Press(point))
    }

    fn current_point(&self) -> Option<Point> {
        Some(self.geometry.normalize(self.raw_x?, self.raw_y?))
    }

    fn lose_sync(&mut self) -> Option<TouchEvent> {
        let cancel = self.press_emitted;
        self.reset();
        self.discard_until_report = true;
        cancel.then_some(TouchEvent::Cancel)
    }

    fn clear_primary_contact(&mut self) {
        self.tracking_id = None;
        self.raw_x = None;
        self.raw_y = None;
        self.last_point = None;
        self.press_emitted = false;
        self.release_pending = false;
    }

    fn reset(&mut self) {
        self.current_slot = Some(0);
        self.clear_primary_contact();
        self.discard_until_report = false;
    }
}

#[cfg(target_os = "linux")]
mod native {
    use super::*;
    use anyhow::{Context, bail};
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, Read};
    use std::os::fd::{AsRawFd, RawFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::PathBuf;

    const EVENTS_PER_READ: usize = 64;
    const MAX_EVENTS_PER_DRAIN: usize = 256;
    const EVDEV_IOCTL_TYPE: u32 = b'E' as u32;
    const IOC_READ: u32 = 2;
    const IOC_TYPE_SHIFT: u32 = 8;
    const IOC_SIZE_SHIFT: u32 = 16;
    const IOC_DIR_SHIFT: u32 = 30;
    const EV_KEY: u16 = 0x01;
    const EV_MAX: u16 = 0x1f;
    const BTN_TOOL_FINGER: u16 = 0x145;
    const BTN_TOUCH: u16 = 0x14a;
    const KEY_MAX: u16 = 0x2ff;
    const ABS_X: u16 = 0x00;
    const ABS_Y: u16 = 0x01;
    const ABS_MAX: u16 = 0x3f;
    const INPUT_PROP_DIRECT: u16 = 0x01;
    const INPUT_PROP_MAX: u16 = 0x1f;

    #[cfg(target_env = "musl")]
    type IoctlRequest = libc::c_int;
    #[cfg(not(target_env = "musl"))]
    type IoctlRequest = libc::c_ulong;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct InputAbsInfo {
        value: i32,
        minimum: i32,
        maximum: i32,
        fuzz: i32,
        flat: i32,
        resolution: i32,
    }

    const _: () = assert!(std::mem::size_of::<InputAbsInfo>() == 24);

    struct SelectedTouchDevice {
        path: PathBuf,
        name: String,
        x: AxisRange,
        y: AxisRange,
    }

    /// Exclusive nonblocking owner of the one direct Type-B touchscreen.
    pub struct Touch {
        file: File,
        path: PathBuf,
        decoder: TypeBDecoder,
        bytes: Vec<u8>,
        grabbed: bool,
    }

    impl Touch {
        pub fn open_exclusive(screen_width: u16, screen_height: u16) -> Result<Self> {
            let selected = select_touch_device()?;
            let geometry = TouchGeometry::new(selected.x, selected.y, screen_width, screen_height)?;
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(&selected.path)
                .with_context(|| format!("open touchscreen {}", selected.path.display()))?;
            set_exclusive_grab(&file, true)
                .with_context(|| format!("grab touchscreen {}", selected.path.display()))?;
            eprintln!(
                "kindle-ui: touch path={} name={:?} x={}..{} y={}..{} screen={}x{}",
                selected.path.display(),
                selected.name,
                selected.x.minimum,
                selected.x.maximum,
                selected.y.minimum,
                selected.y.maximum,
                screen_width,
                screen_height
            );
            Ok(Self {
                file,
                path: selected.path,
                decoder: TypeBDecoder::new(geometry),
                bytes: vec![0; std::mem::size_of::<libc::input_event>() * EVENTS_PER_READ],
                grabbed: true,
            })
        }

        pub fn raw_fd(&self) -> RawFd {
            self.file.as_raw_fd()
        }

        pub fn drain(&mut self) -> io::Result<Vec<TouchEvent>> {
            let mut decoded = Vec::new();
            let mut event_count = 0usize;
            while event_count < MAX_EVENTS_PER_DRAIN {
                let read = match self.file.read(&mut self.bytes) {
                    Ok(0) => {
                        self.decoder.disconnect();
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "event device reached EOF or disappeared",
                        ));
                    }
                    Ok(read) => read,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        self.decoder.disconnect();
                        return Err(error);
                    }
                };
                let record_size = std::mem::size_of::<libc::input_event>();
                let record_count = match complete_record_count(read, record_size) {
                    Ok(count) => count,
                    Err(error) => {
                        self.decoder.disconnect();
                        return Err(error);
                    }
                };
                for chunk in self.bytes[..read].chunks_exact(record_size) {
                    // SAFETY: divisibility was checked, each chunk is one complete
                    // input_event, and unaligned reads accept a byte buffer.
                    let event: libc::input_event =
                        unsafe { std::ptr::read_unaligned(chunk.as_ptr().cast()) };
                    if let Some(input) = self.decoder.feed(event.type_, event.code, event.value) {
                        decoded.push(input);
                    }
                }
                event_count += record_count;
            }
            Ok(decoded)
        }

        pub fn cancel_contact(&mut self) -> Option<TouchEvent> {
            self.decoder.disconnect()
        }

        pub fn release(&mut self) -> io::Result<()> {
            if !self.grabbed {
                return Ok(());
            }
            set_exclusive_grab(&self.file, false)?;
            self.grabbed = false;
            eprintln!(
                "kindle-ui: released touch grab path={}",
                self.path.display()
            );
            Ok(())
        }
    }

    impl Drop for Touch {
        fn drop(&mut self) {
            if self.grabbed
                && let Err(error) = set_exclusive_grab(&self.file, false)
            {
                eprintln!(
                    "kindle-ui: touch grab release failed path={} error={error}; close is fallback",
                    self.path.display()
                );
            }
        }
    }

    fn set_exclusive_grab(file: &File, enabled: bool) -> io::Result<()> {
        const EVIOCGRAB: IoctlRequest = 0x4004_4590_u32 as IoctlRequest;
        let value: libc::c_int = i32::from(enabled);
        // SAFETY: the file is an open evdev descriptor; EVIOCGRAB consumes an
        // integer boolean and does not retain a userspace pointer.
        let result = unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGRAB, value) };
        if result == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn select_touch_device() -> Result<SelectedTouchDevice> {
        let mut paths = Vec::new();
        for entry in fs::read_dir("/dev/input").context("read /dev/input")? {
            let entry = entry.context("read /dev/input entry")?;
            let name = entry.file_name();
            if name.to_str().is_some_and(|name| {
                name.strip_prefix("event").is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
                })
            }) {
                paths.push(entry.path());
            }
        }
        paths.sort_by_key(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("event"))
                .and_then(|number| number.parse::<u32>().ok())
                .unwrap_or(u32::MAX)
        });
        let mut candidates = Vec::new();
        for path in paths {
            let file = File::open(&path)
                .with_context(|| format!("open {} while selecting touchscreen", path.display()))?;
            let name = read_string(&file, eviocgname(256), 256)
                .with_context(|| format!("EVIOCGNAME {}", path.display()))?;
            let event_types = read_bitmap(&file, eviocgbit(0, bitmap_len(EV_MAX)), EV_MAX)?;
            let keys = if bit_is_set(&event_types, EV_KEY) {
                read_bitmap(&file, eviocgbit(EV_KEY, bitmap_len(KEY_MAX)), KEY_MAX)?
            } else {
                vec![0; bitmap_len(KEY_MAX)]
            };
            let absolute = if bit_is_set(&event_types, EV_ABS) {
                read_bitmap(&file, eviocgbit(EV_ABS, bitmap_len(ABS_MAX)), ABS_MAX)?
            } else {
                vec![0; bitmap_len(ABS_MAX)]
            };
            let properties = read_bitmap(
                &file,
                eviocgprop(bitmap_len(INPUT_PROP_MAX)),
                INPUT_PROP_MAX,
            );
            let direct = properties.is_ok_and(|bits| bit_is_set(&bits, INPUT_PROP_DIRECT));
            let legacy = bit_is_set(&absolute, ABS_X)
                && bit_is_set(&absolute, ABS_Y)
                && (bit_is_set(&keys, BTN_TOUCH) || bit_is_set(&keys, BTN_TOOL_FINGER));
            let multitouch = bit_is_set(&absolute, ABS_MT_POSITION_X)
                && bit_is_set(&absolute, ABS_MT_POSITION_Y)
                && bit_is_set(&absolute, ABS_MT_TRACKING_ID);
            if direct && multitouch {
                let x: InputAbsInfo = read_value(&file, eviocgabs(ABS_MT_POSITION_X))?;
                let y: InputAbsInfo = read_value(&file, eviocgabs(ABS_MT_POSITION_Y))?;
                candidates.push(SelectedTouchDevice {
                    path,
                    name,
                    x: AxisRange::new(x.minimum, x.maximum)?,
                    y: AxisRange::new(y.minimum, y.maximum)?,
                });
            } else if direct && legacy {
                eprintln!(
                    "kindle-ui: ignoring legacy-only touchscreen {}; Type-B is required",
                    path.display()
                );
            }
        }
        match candidates.len() {
            1 => Ok(candidates.pop().expect("one candidate")),
            0 => bail!("no readable direct Type-B touchscreen found"),
            count => bail!("{count} direct Type-B touchscreens are ambiguous"),
        }
    }

    fn bitmap_len(maximum_code: u16) -> usize {
        usize::from(maximum_code) / 8 + 1
    }

    fn bit_is_set(bits: &[u8], code: u16) -> bool {
        bits.get(usize::from(code) / 8)
            .is_some_and(|value| value & (1 << (code % 8)) != 0)
    }

    fn read_string(file: &File, request: IoctlRequest, length: usize) -> io::Result<String> {
        let mut bytes = vec![0u8; length];
        ioctl_read(file, request, bytes.as_mut_ptr().cast())?;
        let end = bytes
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(bytes.len());
        Ok(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    fn read_bitmap(file: &File, request: IoctlRequest, maximum_code: u16) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0u8; bitmap_len(maximum_code)];
        ioctl_read(file, request, bytes.as_mut_ptr().cast())?;
        Ok(bytes)
    }

    fn read_value<T: Default>(file: &File, request: IoctlRequest) -> io::Result<T> {
        let mut value = T::default();
        ioctl_read(file, request, (&mut value as *mut T).cast())?;
        Ok(value)
    }

    fn ioctl_read(file: &File, request: IoctlRequest, output: *mut libc::c_void) -> io::Result<()> {
        // SAFETY: callers provide a writable buffer whose size is encoded in
        // request, and file remains open for this metadata-only ioctl.
        let result = unsafe { libc::ioctl(file.as_raw_fd(), request, output) };
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    const fn ioc_read(number: u32, size: usize) -> IoctlRequest {
        ((IOC_READ << IOC_DIR_SHIFT)
            | (EVDEV_IOCTL_TYPE << IOC_TYPE_SHIFT)
            | ((size as u32) << IOC_SIZE_SHIFT)
            | number) as IoctlRequest
    }

    const fn eviocgname(length: usize) -> IoctlRequest {
        ioc_read(0x06, length)
    }

    const fn eviocgprop(length: usize) -> IoctlRequest {
        ioc_read(0x09, length)
    }

    const fn eviocgbit(event_type: u16, length: usize) -> IoctlRequest {
        ioc_read(0x20 + event_type as u32, length)
    }

    const fn eviocgabs(code: u16) -> IoctlRequest {
        ioc_read(0x40 + code as u32, std::mem::size_of::<InputAbsInfo>())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn ioctl_numbers_match_linux_input_uapi() {
            assert_eq!(eviocgname(256) as u32, 0x8100_4506);
            assert_eq!(eviocgabs(ABS_X) as u32, 0x8018_4540);
        }
    }
}

#[cfg(target_os = "linux")]
pub use native::Touch;

fn complete_record_count(byte_count: usize, record_size: usize) -> std::io::Result<usize> {
    if byte_count.checked_rem(record_size) != Some(0) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("read {byte_count} bytes not divisible by input_event size {record_size}"),
        ));
    }
    Ok(byte_count / record_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoder() -> TypeBDecoder {
        TypeBDecoder::new(
            TouchGeometry::new(
                AxisRange::new(0, 1271).unwrap(),
                AxisRange::new(0, 1695).unwrap(),
                1272,
                1696,
            )
            .unwrap(),
        )
    }

    fn begin(decoder: &mut TypeBDecoder, id: i32, x: i32, y: i32) {
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_TRACKING_ID, id), None);
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_POSITION_X, x), None);
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_POSITION_Y, y), None);
    }

    #[test]
    fn observed_sequence_emits_identity_mapped_press_release() {
        let mut decoder = decoder();
        begin(&mut decoder, 0, 636, 848);
        assert_eq!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(Point { x: 636, y: 848 }))
        );
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_TRACKING_ID, -1), None);
        assert_eq!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Release(Point { x: 636, y: 848 }))
        );
    }

    #[test]
    fn incomplete_report_defers_press_and_disconnect_cancels_once() {
        let mut decoder = decoder();
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_TRACKING_ID, 7), None);
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_POSITION_X, 100), None);
        assert_eq!(decoder.feed(EV_SYN, SYN_REPORT, 0), None);
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_POSITION_Y, 200), None);
        assert!(matches!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(_))
        ));
        assert_eq!(decoder.disconnect(), Some(TouchEvent::Cancel));
        assert_eq!(decoder.disconnect(), None);
    }

    #[test]
    fn secondary_slot_is_never_promoted() {
        let mut decoder = decoder();
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_SLOT, 1), None);
        begin(&mut decoder, 10, 300, 400);
        assert_eq!(decoder.feed(EV_SYN, SYN_REPORT, 0), None);
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_SLOT, 0), None);
        begin(&mut decoder, 11, 500, 600);
        assert_eq!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(Point { x: 500, y: 600 }))
        );
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_SLOT, 1), None);
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_TRACKING_ID, -1), None);
        assert_eq!(decoder.feed(EV_SYN, SYN_REPORT, 0), None);
        assert_eq!(decoder.disconnect(), Some(TouchEvent::Cancel));
    }

    #[test]
    fn dropped_sync_cancels_discards_partial_report_and_recovers() {
        let mut decoder = decoder();
        begin(&mut decoder, 20, 700, 800);
        assert!(matches!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(_))
        ));
        assert_eq!(
            decoder.feed(EV_SYN, SYN_DROPPED, 0),
            Some(TouchEvent::Cancel)
        );
        begin(&mut decoder, 21, 900, 1000);
        assert_eq!(decoder.feed(EV_SYN, SYN_REPORT, 0), None);
        begin(&mut decoder, 22, 901, 1001);
        assert_eq!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(Point { x: 901, y: 1001 }))
        );
    }

    #[test]
    fn replacement_tracking_id_cancels_before_new_press() {
        let mut decoder = decoder();
        begin(&mut decoder, 30, 10, 20);
        assert!(matches!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(_))
        ));
        assert_eq!(
            decoder.feed(EV_ABS, ABS_MT_TRACKING_ID, 31),
            Some(TouchEvent::Cancel)
        );
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_POSITION_X, 11), None);
        assert_eq!(decoder.feed(EV_ABS, ABS_MT_POSITION_Y, 21), None);
        assert_eq!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(Point { x: 11, y: 21 }))
        );
    }

    #[test]
    fn coordinates_scale_round_and_clamp() {
        let geometry = TouchGeometry::new(
            AxisRange::new(100, 1100).unwrap(),
            AxisRange::new(-100, 900).unwrap(),
            101,
            201,
        )
        .unwrap();
        let mut decoder = TypeBDecoder::new(geometry);
        begin(&mut decoder, 50, 600, 400);
        assert_eq!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(Point { x: 50, y: 100 }))
        );
        assert_eq!(decoder.disconnect(), Some(TouchEvent::Cancel));
        begin(&mut decoder, 51, 2000, -200);
        assert_eq!(
            decoder.feed(EV_SYN, SYN_REPORT, 0),
            Some(TouchEvent::Press(Point { x: 100, y: 0 }))
        );
    }

    #[test]
    fn invalid_geometry_and_event_records_are_rejected() {
        assert!(AxisRange::new(1, 1).is_err());
        let valid = AxisRange::new(0, 1).unwrap();
        assert!(TouchGeometry::new(valid, valid, 0, 1).is_err());
        assert!(TouchGeometry::new(valid, valid, 1, 0).is_err());
        assert!(TouchGeometry::new(valid, valid, 32_769, 1).is_err());
        assert_eq!(complete_record_count(48, 16).unwrap(), 3);
        assert_eq!(
            complete_record_count(47, 16).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(
            complete_record_count(0, 0).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }
}
