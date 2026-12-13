//! PW6 HWTCON Gray8 framebuffer access and bounded E-Ink updates.

use anyhow::{Context, Result, ensure};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn validate(self, screen_width: u32, screen_height: u32) -> Result<Self> {
        ensure!(
            screen_width > 0 && screen_height > 0,
            "empty visible screen"
        );
        ensure!(self.width > 0 && self.height > 0, "empty update region");
        let right = self
            .x
            .checked_add(self.width)
            .context("update region x overflow")?;
        let bottom = self
            .y
            .checked_add(self.height)
            .context("update region y overflow")?;
        ensure!(
            right <= screen_width && bottom <= screen_height,
            "update region exceeds visible screen"
        );
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Waveform {
    /// Full grayscale refresh for restoring the Kindle screen.
    Gc16,
    /// Grayscale transition confined to the changed region.
    Gc16Partial,
    /// Fast partial update for black and white transitions.
    Du,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DisplayInfo {
    pub driver: String,
    pub width: u16,
    pub height: u16,
    pub line_length: usize,
    pub memory_len: usize,
}

#[cfg(target_os = "linux")]
mod native {
    use super::*;
    use anyhow::bail;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::fd::AsRawFd;
    use std::ptr::NonNull;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct Damage {
        region: Rect,
        waveform: Waveform,
    }

    const FBIOGET_VSCREENINFO: libc::c_ulong = 0x4600;
    const FBIOGET_FSCREENINFO: libc::c_ulong = 0x4602;
    const FB_VISUAL_MONO10: u32 = 1;
    const WAVEFORM_DU: u32 = 1;
    const WAVEFORM_GC16: u32 = 2;
    const UPDATE_MODE_PARTIAL: u32 = 0;
    const UPDATE_MODE_FULL: u32 = 1;
    const TEMP_USE_AMBIENT: i32 = 0x1000;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct FbBitfield {
        offset: u32,
        length: u32,
        msb_right: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct FbFixScreeninfo {
        id: [u8; 16],
        smem_start: libc::c_ulong,
        smem_len: u32,
        kind: u32,
        type_aux: u32,
        visual: u32,
        xpanstep: u16,
        ypanstep: u16,
        ywrapstep: u16,
        line_length: u32,
        mmio_start: libc::c_ulong,
        mmio_len: u32,
        accel: u32,
        capabilities: u16,
        reserved: [u16; 2],
    }

    #[repr(C)]
    #[derive(Default)]
    struct FbVarScreeninfo {
        xres: u32,
        yres: u32,
        xres_virtual: u32,
        yres_virtual: u32,
        xoffset: u32,
        yoffset: u32,
        bits_per_pixel: u32,
        grayscale: u32,
        red: FbBitfield,
        green: FbBitfield,
        blue: FbBitfield,
        transp: FbBitfield,
        nonstd: u32,
        activate: u32,
        height: u32,
        width: u32,
        accel_flags: u32,
        pixclock: u32,
        left_margin: u32,
        right_margin: u32,
        upper_margin: u32,
        lower_margin: u32,
        hsync_len: u32,
        vsync_len: u32,
        sync: u32,
        vmode: u32,
        rotate: u32,
        colorspace: u32,
        reserved: [u32; 4],
    }

    const _: () = {
        assert!(std::mem::size_of::<FbVarScreeninfo>() == 160);
        #[cfg(target_pointer_width = "32")]
        assert!(std::mem::size_of::<FbFixScreeninfo>() == 68);
        #[cfg(target_pointer_width = "64")]
        assert!(std::mem::size_of::<FbFixScreeninfo>() == 80);
    };

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    struct UpdateRegion {
        top: u32,
        left: u32,
        width: u32,
        height: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    struct AltBufferData {
        phys_addr: u32,
        width: u32,
        height: u32,
        alt_update_region: UpdateRegion,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    struct SwipeData {
        direction: u32,
        steps: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct UpdateMarkerData {
        update_marker: u32,
        collision_test: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct UpdateDataMtk {
        update_region: UpdateRegion,
        waveform_mode: u32,
        update_mode: u32,
        update_marker: u32,
        temp: i32,
        flags: u32,
        dither_mode: i32,
        quant_bit: i32,
        alt_buffer_data: AltBufferData,
        swipe_data: SwipeData,
        hist_bw_waveform_mode: u32,
        hist_gray_waveform_mode: u32,
        ts_pxp: u32,
        ts_epdc: u32,
    }

    const SEND_UPDATE_MTK: u32 = 0x4060_462e;
    const WAIT_FOR_UPDATE_COMPLETE: u32 = 0xc008_462f;

    const _: () = {
        assert!(std::mem::size_of::<UpdateRegion>() == 16);
        assert!(std::mem::size_of::<AltBufferData>() == 28);
        assert!(std::mem::size_of::<SwipeData>() == 8);
        assert!(std::mem::size_of::<UpdateMarkerData>() == 8);
        assert!(std::mem::size_of::<UpdateDataMtk>() == 96);
        assert!(std::mem::offset_of!(UpdateDataMtk, alt_buffer_data) == 44);
        assert!(std::mem::offset_of!(UpdateDataMtk, swipe_data) == 72);
        assert!(std::mem::offset_of!(UpdateDataMtk, ts_epdc) == 92);
    };

    #[derive(Clone, Copy, Debug)]
    struct Geometry {
        xres: u32,
        yres: u32,
        xres_virtual: u32,
        yres_virtual: u32,
        xoffset: u32,
        yoffset: u32,
        bits_per_pixel: u32,
        line_length: u32,
        smem_len: u32,
    }

    impl Geometry {
        fn mapping_len(self) -> Result<usize> {
            ensure!(
                self.xres > 0 && self.yres > 0 && self.bits_per_pixel == 8,
                "framebuffer must be nonempty Gray8"
            );
            let right = self
                .xoffset
                .checked_add(self.xres)
                .context("framebuffer horizontal offset overflow")?;
            let bottom = self
                .yoffset
                .checked_add(self.yres)
                .context("framebuffer vertical offset overflow")?;
            ensure!(
                right <= self.xres_virtual && bottom <= self.yres_virtual,
                "visible framebuffer exceeds virtual dimensions"
            );
            ensure!(
                self.line_length >= self.xres_virtual,
                "Gray8 line length is shorter than the virtual row"
            );
            let line_length = usize::try_from(self.line_length)?;
            let virtual_bytes = line_length
                .checked_mul(usize::try_from(self.yres_virtual)?)
                .context("virtual framebuffer byte count overflow")?;
            ensure!(
                virtual_bytes <= usize::try_from(self.smem_len)?,
                "virtual framebuffer exceeds reported memory length"
            );
            let visible_bytes = line_length
                .checked_mul(usize::try_from(bottom)?)
                .context("visible framebuffer byte count overflow")?;
            ensure!(visible_bytes > 0, "empty visible framebuffer mapping");
            Ok(visible_bytes)
        }
    }

    /// Single owner of the visible framebuffer mapping and its initial pixels.
    /// Dropping without an explicit restore makes one best-effort restoration.
    pub struct Display {
        file: File,
        address: NonNull<u8>,
        mapping_len: usize,
        geometry: Geometry,
        info: DisplayInfo,
        snapshot: Option<Vec<u8>>,
        next_marker: u32,
    }

    impl Display {
        pub fn open() -> Result<Self> {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/fb0")
                .context("open /dev/fb0")?;
            let fixed = fixed_info(&file).context("FBIOGET_FSCREENINFO")?;
            let variable = variable_info(&file).context("FBIOGET_VSCREENINFO")?;
            let id_end = fixed
                .id
                .iter()
                .position(|&byte| byte == 0)
                .unwrap_or(fixed.id.len());
            let driver = String::from_utf8_lossy(&fixed.id[..id_end]).into_owned();
            ensure!(
                driver == "hwtcon_v2",
                "unsupported framebuffer driver {driver:?}"
            );
            ensure!(variable.rotate == 0, "rotated framebuffer is unsupported");
            ensure!(fixed.kind == 0, "framebuffer is not packed pixels");
            ensure!(
                fixed.visual == FB_VISUAL_MONO10,
                "framebuffer visual is not FB_VISUAL_MONO10"
            );
            ensure!(
                variable.bits_per_pixel == 8 && variable.grayscale == 1 && variable.nonstd == 0,
                "framebuffer format is not standard 8-bit grayscale"
            );
            ensure!(
                variable.xres <= i16::MAX as u32 && variable.yres <= i16::MAX as u32,
                "framebuffer dimensions exceed touch coordinate range"
            );
            let geometry = Geometry {
                xres: variable.xres,
                yres: variable.yres,
                xres_virtual: variable.xres_virtual,
                yres_virtual: variable.yres_virtual,
                xoffset: variable.xoffset,
                yoffset: variable.yoffset,
                bits_per_pixel: variable.bits_per_pixel,
                line_length: fixed.line_length,
                smem_len: fixed.smem_len,
            };
            let mapping_len = geometry.mapping_len()?;
            ensure!(
                mapping_len <= isize::MAX as usize,
                "framebuffer mapping too large"
            );
            let info = DisplayInfo {
                driver,
                width: u16::try_from(variable.xres)?,
                height: u16::try_from(variable.yres)?,
                line_length: usize::try_from(fixed.line_length)?,
                memory_len: usize::try_from(fixed.smem_len)?,
            };

            // SAFETY: the file remains owned by Display, geometry was checked
            // against kernel metadata, and MAP_SHARED writes target the display.
            let address = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    mapping_len,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    file.as_raw_fd(),
                    0,
                )
            };
            if address == libc::MAP_FAILED {
                return Err(io::Error::last_os_error()).context("mmap visible framebuffer");
            }
            let Some(address) = NonNull::new(address.cast::<u8>()) else {
                // SAFETY: this releases the successful mapping just returned.
                unsafe { libc::munmap(address, mapping_len) };
                bail!("mmap returned a null framebuffer address");
            };
            let mut display = Self {
                file,
                address,
                mapping_len,
                geometry,
                info,
                snapshot: None,
                next_marker: std::process::id().max(1),
            };
            let mut snapshot = Vec::new();
            snapshot
                .try_reserve_exact(mapping_len)
                .context("allocate framebuffer snapshot")?;
            snapshot.resize(mapping_len, 0);
            for (offset, byte) in snapshot.iter_mut().enumerate() {
                // SAFETY: offset is inside the live mapping; volatile access
                // preserves the device-memory read semantics.
                *byte = unsafe { std::ptr::read_volatile(address.as_ptr().add(offset)) };
            }
            display.snapshot = Some(snapshot);
            Ok(display)
        }

        pub fn info(&self) -> &DisplayInfo {
            &self.info
        }

        /// Copy one full-screen Gray8 canvas region, then submit and wait for
        /// its marker. No update is submitted while another call is waiting.
        pub fn present(
            &mut self,
            pixels: &[u8],
            stride: usize,
            region: Rect,
            waveform: Waveform,
        ) -> Result<()> {
            self.write_region(pixels, stride, region)?;
            self.refresh(region, waveform)
        }

        /// Repaint changed pixels using DU for monochrome and partial GC16 for gray.
        pub fn present_changed(
            &mut self,
            pixels: &[u8],
            stride: usize,
            region: Rect,
        ) -> Result<()> {
            if let Some(damage) = self.visible_damage(pixels, stride, region)? {
                self.present(pixels, stride, damage.region, damage.waveform)?;
            }
            Ok(())
        }

        fn visible_damage(
            &self,
            pixels: &[u8],
            stride: usize,
            region: Rect,
        ) -> Result<Option<Damage>> {
            region.validate(u32::from(self.info.width), u32::from(self.info.height))?;
            let width = usize::from(self.info.width);
            let height = usize::from(self.info.height);
            ensure!(
                stride >= width
                    && stride
                        .checked_mul(height)
                        .is_some_and(|required| pixels.len() >= required),
                "invalid canvas size for framebuffer comparison"
            );
            let xoffset = usize::try_from(self.geometry.xoffset)?;
            let yoffset = usize::try_from(self.geometry.yoffset)?;
            let x = usize::try_from(region.x)?;
            let y = usize::try_from(region.y)?;
            let right_edge = usize::try_from(region.x + region.width)?;
            let bottom_edge = usize::try_from(region.y + region.height)?;
            let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
            let mut waveform = Waveform::Du;
            for row in y..bottom_edge {
                let offset = (yoffset + row) * self.info.line_length + xoffset + x;
                let source = &pixels[row * stride + x..row * stride + right_edge];
                for (index, &expected) in source.iter().enumerate() {
                    // SAFETY: Display::open validated the visible page against the full mapping.
                    let actual = unsafe {
                        std::ptr::read_volatile(self.address.as_ptr().add(offset + index))
                    };
                    if actual != expected {
                        let column = x + index;
                        left = left.min(column);
                        top = top.min(row);
                        right = right.max(column + 1);
                        bottom = row + 1;
                        if !matches!(actual, 0 | 255) || !matches!(expected, 0 | 255) {
                            waveform = Waveform::Gc16Partial;
                        }
                    }
                }
            }
            Ok((left < right).then(|| Damage {
                region: Rect {
                    x: left as u32,
                    y: top as u32,
                    width: (right - left) as u32,
                    height: (bottom - top) as u32,
                },
                waveform,
            }))
        }

        pub fn refresh(&mut self, region: Rect, waveform: Waveform) -> Result<()> {
            region.validate(u32::from(self.info.width), u32::from(self.info.height))?;
            let marker = self.next_marker;
            self.next_marker = self.next_marker.wrapping_add(1).max(1);
            let mut request = update_request(region, marker, waveform);
            // SAFETY: the request has the compile-checked firmware ABI and
            // remains a stable mutable buffer for the duration of the ioctl.
            let result =
                unsafe { libc::ioctl(self.file.as_raw_fd(), SEND_UPDATE_MTK as _, &mut request) };
            if result == -1 {
                return Err(io::Error::last_os_error()).context("MXCFB_SEND_UPDATE_MTK");
            }
            ensure!(result == 0, "unexpected MXCFB send-update result {result}");
            let mut marker_data = UpdateMarkerData {
                update_marker: marker,
                collision_test: 0,
            };
            // SAFETY: marker_data is a live writable ABI buffer and the file
            // remains open. A zero return is not treated as visual proof.
            let result = unsafe {
                libc::ioctl(
                    self.file.as_raw_fd(),
                    WAIT_FOR_UPDATE_COMPLETE as _,
                    &mut marker_data,
                )
            };
            if result == -1 {
                return Err(io::Error::last_os_error()).context("MXCFB_WAIT_FOR_UPDATE_COMPLETE");
            }
            ensure!(result == 0, "unexpected MXCFB completion result {result}");
            Ok(())
        }

        /// Restore the bytes captured before the first application write and
        /// request one full-screen GC16 refresh. The operation is idempotent.
        pub fn restore(&mut self) -> Result<()> {
            let Some(snapshot) = self.snapshot.take() else {
                return Ok(());
            };
            self.write_raw(0, &snapshot)?;
            self.refresh(
                Rect {
                    x: 0,
                    y: 0,
                    width: u32::from(self.info.width),
                    height: u32::from(self.info.height),
                },
                Waveform::Gc16,
            )
        }

        /// Leave display restoration to firmware during a power transition.
        pub fn leave_for_firmware(&mut self) {
            self.snapshot = None;
        }

        fn write_region(&mut self, pixels: &[u8], stride: usize, region: Rect) -> Result<()> {
            region.validate(u32::from(self.info.width), u32::from(self.info.height))?;
            let width = usize::try_from(region.width)?;
            let height = usize::try_from(region.height)?;
            ensure!(
                stride >= usize::from(self.info.width),
                "canvas stride too short"
            );
            let required = stride
                .checked_mul(usize::from(self.info.height))
                .context("canvas byte length overflow")?;
            ensure!(pixels.len() >= required, "canvas byte buffer too short");
            let source_x = usize::try_from(region.x)?;
            let source_y = usize::try_from(region.y)?;
            let first_x = usize::try_from(self.geometry.xoffset)?
                .checked_add(source_x)
                .context("framebuffer x offset overflow")?;
            let first_y = usize::try_from(self.geometry.yoffset)?
                .checked_add(source_y)
                .context("framebuffer y offset overflow")?;
            let mut rows = Vec::new();
            rows.try_reserve_exact(height)
                .context("allocate framebuffer row validation")?;
            for row in 0..height {
                let target = first_y
                    .checked_add(row)
                    .and_then(|y| y.checked_mul(self.info.line_length))
                    .and_then(|start| start.checked_add(first_x))
                    .context("framebuffer write offset overflow")?;
                let source = source_y
                    .checked_add(row)
                    .and_then(|y| y.checked_mul(stride))
                    .and_then(|start| start.checked_add(source_x))
                    .context("canvas row offset overflow")?;
                ensure!(
                    target
                        .checked_add(width)
                        .is_some_and(|end| end <= self.mapping_len),
                    "framebuffer write exceeds mapping"
                );
                ensure!(
                    source
                        .checked_add(width)
                        .is_some_and(|end| end <= pixels.len()),
                    "canvas row exceeds pixel buffer"
                );
                rows.push((target, source));
            }
            for (target, source) in rows {
                self.write_raw(target, &pixels[source..source + width])?;
            }
            Ok(())
        }

        fn write_raw(&mut self, offset: usize, bytes: &[u8]) -> Result<()> {
            ensure!(
                offset
                    .checked_add(bytes.len())
                    .is_some_and(|end| end <= self.mapping_len),
                "framebuffer write exceeds mapping"
            );
            for (index, &byte) in bytes.iter().enumerate() {
                // SAFETY: the complete range was checked and this owner holds
                // the only Rust mapping writer. Volatile stores target device memory.
                unsafe {
                    std::ptr::write_volatile(self.address.as_ptr().add(offset + index), byte)
                };
            }
            Ok(())
        }
    }

    impl Drop for Display {
        fn drop(&mut self) {
            if self.snapshot.is_some()
                && let Err(error) = self.restore()
            {
                eprintln!("kindle-ui: framebuffer restoration failed: {error:#}");
            }
            // SAFETY: this owner retains the exact successful mmap address and
            // length, and no pointer escapes the mapping owner.
            if unsafe { libc::munmap(self.address.as_ptr().cast(), self.mapping_len) } != 0 {
                eprintln!(
                    "kindle-ui: munmap framebuffer failed: {}",
                    io::Error::last_os_error()
                );
            }
        }
    }

    fn fixed_info(file: &File) -> io::Result<FbFixScreeninfo> {
        let mut info = FbFixScreeninfo::default();
        // SAFETY: info has the checked Linux UAPI layout and remains writable.
        let result = unsafe { libc::ioctl(file.as_raw_fd(), FBIOGET_FSCREENINFO as _, &mut info) };
        ioctl_result(result)?;
        Ok(info)
    }

    fn variable_info(file: &File) -> io::Result<FbVarScreeninfo> {
        let mut info = FbVarScreeninfo::default();
        // SAFETY: info has the checked Linux UAPI layout and remains writable.
        let result = unsafe { libc::ioctl(file.as_raw_fd(), FBIOGET_VSCREENINFO as _, &mut info) };
        ioctl_result(result)?;
        Ok(info)
    }

    fn ioctl_result(result: libc::c_int) -> io::Result<()> {
        match result {
            0 => Ok(()),
            -1 => Err(io::Error::last_os_error()),
            other => Err(io::Error::other(format!(
                "unexpected framebuffer ioctl return value {other}"
            ))),
        }
    }

    fn update_request(region: Rect, marker: u32, waveform: Waveform) -> UpdateDataMtk {
        let (waveform_mode, update_mode) = match waveform {
            Waveform::Gc16 => (WAVEFORM_GC16, UPDATE_MODE_FULL),
            Waveform::Gc16Partial => (WAVEFORM_GC16, UPDATE_MODE_PARTIAL),
            Waveform::Du => (WAVEFORM_DU, UPDATE_MODE_PARTIAL),
        };
        UpdateDataMtk {
            update_region: UpdateRegion {
                top: region.y,
                left: region.x,
                width: region.width,
                height: region.height,
            },
            waveform_mode,
            update_mode,
            update_marker: marker,
            temp: TEMP_USE_AMBIENT,
            hist_bw_waveform_mode: WAVEFORM_DU,
            hist_gray_waveform_mode: WAVEFORM_GC16,
            ..UpdateDataMtk::default()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn pw6_geometry_maps_only_the_visible_page() {
            let geometry = Geometry {
                xres: 1272,
                yres: 1696,
                xres_virtual: 1272,
                yres_virtual: 3392,
                xoffset: 0,
                yoffset: 0,
                bits_per_pixel: 8,
                line_length: 1272,
                smem_len: 4_314_624,
            };
            assert_eq!(geometry.mapping_len().unwrap(), 2_157_312);
        }

        #[test]
        fn offsets_and_virtual_bounds_are_validated() {
            let geometry = Geometry {
                xres: 9,
                yres: 2,
                xres_virtual: 12,
                yres_virtual: 6,
                xoffset: 2,
                yoffset: 3,
                bits_per_pixel: 8,
                line_length: 16,
                smem_len: 96,
            };
            assert_eq!(geometry.mapping_len().unwrap(), 80);
            assert!(
                Geometry {
                    xres: 0,
                    ..geometry
                }
                .mapping_len()
                .is_err()
            );
            assert!(
                Geometry {
                    xoffset: u32::MAX,
                    ..geometry
                }
                .mapping_len()
                .is_err()
            );
            assert!(
                Geometry {
                    line_length: 11,
                    ..geometry
                }
                .mapping_len()
                .is_err()
            );
            assert!(
                Geometry {
                    smem_len: 80,
                    ..geometry
                }
                .mapping_len()
                .is_err()
            );
        }

        #[test]
        fn partial_write_copies_the_matching_canvas_region_to_the_visible_page() {
            let geometry = Geometry {
                xres: 5,
                yres: 4,
                xres_virtual: 8,
                yres_virtual: 6,
                xoffset: 2,
                yoffset: 1,
                bits_per_pixel: 8,
                line_length: 10,
                smem_len: 60,
            };
            let mapping_len = geometry.mapping_len().unwrap();
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/zero")
                .unwrap();
            // SAFETY: the test maps exactly mapping_len accessible bytes and
            // transfers ownership of the mapping to Display for cleanup.
            let address = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    mapping_len,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE,
                    file.as_raw_fd(),
                    0,
                )
            };
            assert_ne!(address, libc::MAP_FAILED);
            let mut display = Display {
                file,
                address: NonNull::new(address.cast()).unwrap(),
                mapping_len,
                geometry,
                info: DisplayInfo {
                    driver: "test".into(),
                    width: 5,
                    height: 4,
                    line_length: 10,
                    memory_len: 60,
                },
                snapshot: None,
                next_marker: 1,
            };
            let canvas: Vec<u8> = (1..=28).collect();
            display
                .write_region(
                    &canvas,
                    7,
                    Rect {
                        x: 1,
                        y: 2,
                        width: 3,
                        height: 2,
                    },
                )
                .unwrap();

            let mut expected = vec![0; mapping_len];
            expected[33..36].copy_from_slice(&[16, 17, 18]);
            expected[43..46].copy_from_slice(&[23, 24, 25]);
            // SAFETY: Display still owns all mapping_len readable bytes.
            let actual =
                unsafe { std::slice::from_raw_parts(display.address.as_ptr(), mapping_len) };
            assert_eq!(actual, expected);

            let screen = Rect {
                x: 0,
                y: 0,
                width: 5,
                height: 4,
            };
            let monochrome = [0; 28];
            display.write_region(&monochrome, 7, screen).unwrap();
            assert_eq!(
                display.visible_damage(&monochrome, 7, screen).unwrap(),
                None
            );
            display.write_raw(38, &[255]).unwrap();
            assert_eq!(
                display.visible_damage(&monochrome, 7, screen).unwrap(),
                None
            );
            display.write_raw(33, &[255]).unwrap();
            display.write_raw(46, &[255]).unwrap();
            let region = Rect {
                x: 1,
                y: 2,
                width: 4,
                height: 2,
            };
            assert_eq!(
                display.visible_damage(&monochrome, 7, screen).unwrap(),
                Some(Damage {
                    region,
                    waveform: Waveform::Du,
                })
            );
            display.write_raw(33, &[128]).unwrap();
            assert_eq!(
                display.visible_damage(&monochrome, 7, screen).unwrap(),
                Some(Damage {
                    region,
                    waveform: Waveform::Gc16Partial,
                })
            );
            let bottom_right = Rect {
                x: 4,
                y: 3,
                width: 1,
                height: 1,
            };
            assert_eq!(
                display
                    .visible_damage(&monochrome, 7, bottom_right)
                    .unwrap(),
                Some(Damage {
                    region: bottom_right,
                    waveform: Waveform::Du,
                })
            );
            assert!(display.visible_damage(&monochrome, 4, screen).is_err());
        }

        #[test]
        fn requests_use_pw6_waveform_and_region_policy() {
            let region = Rect {
                x: 10,
                y: 20,
                width: 30,
                height: 40,
            };
            let full = update_request(region, 7, Waveform::Gc16);
            assert_eq!(full.waveform_mode, WAVEFORM_GC16);
            assert_eq!(full.update_mode, UPDATE_MODE_FULL);
            assert_eq!(full.update_marker, 7);
            assert_eq!(full.temp, TEMP_USE_AMBIENT);
            assert_eq!(full.update_region.left, 10);
            assert_eq!(full.update_region.top, 20);
            let partial = update_request(region, 8, Waveform::Du);
            assert_eq!(partial.waveform_mode, WAVEFORM_DU);
            assert_eq!(partial.update_mode, UPDATE_MODE_PARTIAL);
            let repair = update_request(region, 9, Waveform::Gc16Partial);
            assert_eq!(repair.waveform_mode, WAVEFORM_GC16);
            assert_eq!(repair.update_mode, UPDATE_MODE_PARTIAL);
            assert_eq!(repair.update_region, full.update_region);
        }
    }
}

#[cfg(target_os = "linux")]
pub use native::Display;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_region_accepts_last_pixel_and_rejects_invalid_bounds() {
        assert_eq!(
            Rect {
                x: 1271,
                y: 1695,
                width: 1,
                height: 1
            }
            .validate(1272, 1696)
            .unwrap(),
            Rect {
                x: 1271,
                y: 1695,
                width: 1,
                height: 1
            }
        );
        for region in [
            Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 1,
            },
            Rect {
                x: 0,
                y: 0,
                width: 1,
                height: 0,
            },
            Rect {
                x: 1272,
                y: 0,
                width: 1,
                height: 1,
            },
            Rect {
                x: 0,
                y: 1696,
                width: 1,
                height: 1,
            },
            Rect {
                x: u32::MAX,
                y: 0,
                width: 2,
                height: 1,
            },
        ] {
            assert!(region.validate(1272, 1696).is_err(), "accepted {region:?}");
        }
    }
}
