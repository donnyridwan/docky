//! Balik arah scroll lewat event tap (Quartz Event Services).
//!
//! Event tap dipasang hanya untuk event scroll, jadi Docky tidak pernah melihat
//! ketikan atau klik. Tap yang bisa mengubah event butuh izin pengguna; nama izin
//! itu berubah di macOS 27 (lihat `InputPane`).

use std::ffi::{c_char, c_void, CStr};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, Thread};
use std::time::Duration;

use docky_core::scroll::{axes_to_reverse, source_of, AxisDelta, InputPane, ScrollSettings, ScrollStatus};
use objc2_core_foundation::{
    kCFBooleanTrue, kCFRunLoopDefaultMode, CFBoolean, CFDictionary, CFMachPort, CFRetained, CFRunLoop,
    CFRunLoopSource, CFString,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType,
};
use objc2_foundation::NSProcessInfo;

use super::macos::run_open;

/// Seberapa sering izin dicek saat tap terpasang. Kalau izin dicabut selagi tap
/// aktif, macOS bisa menahan input sampai tap dilepas, jadi jangan terlalu lama.
const CHECK_EVERY: Duration = Duration::from_millis(500);
const RETRY_EVERY: Duration = Duration::from_secs(1);

// Alamat lama ini tetap membuka bagian yang benar di macOS 27.3
// ("System & App Protection Override").
const INPUT_PANE_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: Option<&CFDictionary>) -> u8;
}

pub(super) fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

pub(super) fn trusted_with(options: &CFDictionary) -> bool {
    unsafe { AXIsProcessTrustedWithOptions(Some(options)) != 0 }
}

/// Alamat fungsi atau konstanta sistem yang mungkin tidak ada di versi macOS ini.
pub(super) fn symbol(name: &CStr) -> Option<NonNull<c_void>> {
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    /// `RTLD_DEFAULT` di macOS.
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    NonNull::new(unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) })
}

/// Nama izin yang harus dicari pengguna di macOS ini.
pub fn input_pane() -> InputPane {
    let v = NSProcessInfo::processInfo().operatingSystemVersion();
    InputPane::for_macos(v.majorVersion, v.minorVersion)
}

/// Minta izin: munculkan dialog macOS (sampai 27.2) dan buka bagian Pengaturan
/// yang sesuai. Mulai 27.3 dialog itu tidak muncul lagi, jadi pengguna menambahkan
/// Docky sendiri lewat tombol +.
pub fn request_input_permission() {
    if input_pane() != InputPane::ProtectionOverride {
        unsafe {
            if let Some(yes) = kCFBooleanTrue {
                let options = CFDictionary::<CFString, CFBoolean>::from_slices(&[kAXTrustedCheckOptionPrompt], &[yes]);
                trusted_with(options.as_opaque());
            }
        }
    }
    if let Err(e) = run_open(&[INPUT_PANE_URL]) {
        eprintln!("Docky: Pengaturan macOS tidak bisa dibuka: {e}");
    }
}

/// Dibaca callback event tap di setiap event, jadi tanpa kunci.
struct Shared {
    settings: AtomicU8,
    status: AtomicU8,
}

pub struct ScrollReverser {
    shared: Arc<Shared>,
    thread: Thread,
}

impl ScrollReverser {
    /// Mulai thread pengelola tap. Thread ini tidur sampai fitur dinyalakan.
    pub fn start() -> Self {
        let shared = Arc::new(Shared { settings: AtomicU8::new(0), status: AtomicU8::new(0) });
        let worker = shared.clone();
        let handle = thread::Builder::new()
            .name("docky-scroll".into())
            .spawn(move || run(worker))
            .expect("thread scroll");
        ScrollReverser { shared, thread: handle.thread().clone() }
    }

    pub fn set(&self, settings: ScrollSettings) {
        self.shared.settings.store(settings.to_bits(), Ordering::Relaxed);
        self.thread.unpark();
    }

    pub fn status(&self) -> ScrollStatus {
        ScrollStatus::from_u8(self.shared.status.load(Ordering::Relaxed))
    }
}

fn run(shared: Arc<Shared>) {
    let mut tap: Option<Tap> = None;
    loop {
        let settings = ScrollSettings::from_bits(shared.settings.load(Ordering::Relaxed));
        let set_status = |s: ScrollStatus| shared.status.store(s as u8, Ordering::Relaxed);
        if !settings.has_effect() {
            tap = None;
            set_status(ScrollStatus::Off);
            thread::park();
            continue;
        }
        if !is_trusted() {
            // Lepas dulu, baru lapor: selama tap terpasang tanpa izin, input bisa tertahan.
            tap = None;
            set_status(ScrollStatus::NeedsPermission);
            thread::park_timeout(RETRY_EVERY);
            continue;
        }
        if tap.is_none() {
            tap = Tap::install(&shared);
        }
        let Some(tap) = &tap else {
            set_status(ScrollStatus::Blocked);
            thread::park_timeout(RETRY_EVERY);
            continue;
        };
        tap.ensure_enabled();
        set_status(ScrollStatus::Active);
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, CHECK_EVERY.as_secs_f64(), false);
    }
}

struct Tap {
    port: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    /// Alamatnya dipegang callback, jadi harus hidup selama tap terpasang.
    _shared: Arc<Shared>,
}

impl Tap {
    /// Pasang tap di run loop thread ini. `None` kalau macOS menolak.
    fn install(shared: &Arc<Shared>) -> Option<Self> {
        let user_info = Arc::as_ptr(shared) as *mut c_void;
        let port = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                // Setelah tap lain, supaya hasil driver mouse ikut dibalik.
                CGEventTapPlacement::TailAppendEventTap,
                CGEventTapOptions::Default,
                1 << CGEventType::ScrollWheel.0,
                Some(on_event),
                user_info,
            )
        }?;
        let Some(source) = CFMachPort::new_run_loop_source(None, Some(&port), 0) else {
            port.invalidate();
            return None;
        };
        CFRunLoop::current()?.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
        Some(Tap { port, source, _shared: shared.clone() })
    }

    /// macOS mematikan tap yang dianggap lambat; nyalakan lagi.
    fn ensure_enabled(&self) {
        if !CGEvent::tap_is_enabled(&self.port) {
            CGEvent::tap_enable(&self.port, true);
        }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.port, false);
        if let Some(run_loop) = CFRunLoop::current() {
            run_loop.remove_source(Some(&self.source), unsafe { kCFRunLoopDefaultMode });
        }
        self.port.invalidate();
    }
}

unsafe extern "C-unwind" fn on_event(
    _proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    user_info: *mut c_void,
) -> *mut CGEvent {
    if kind == CGEventType::ScrollWheel {
        let shared = unsafe { &*(user_info as *const Shared) };
        let settings = ScrollSettings::from_bits(shared.settings.load(Ordering::Relaxed));
        reverse(unsafe { event.as_ref() }, settings);
    } else if let Some(run_loop) = CFRunLoop::current() {
        // Tap dimatikan macOS: kembali ke `run`, yang mengecek izin lalu menyalakannya lagi.
        run_loop.stop();
    }
    event.as_ptr()
}

type Fields = (CGEventField, CGEventField, CGEventField, u32);
const VERTICAL: Fields = (
    CGEventField::ScrollWheelEventDeltaAxis1,
    CGEventField::ScrollWheelEventFixedPtDeltaAxis1,
    CGEventField::ScrollWheelEventPointDeltaAxis1,
    hid::SCROLL_Y,
);
const HORIZONTAL: Fields = (
    CGEventField::ScrollWheelEventDeltaAxis2,
    CGEventField::ScrollWheelEventFixedPtDeltaAxis2,
    CGEventField::ScrollWheelEventPointDeltaAxis2,
    hid::SCROLL_X,
);

fn read_axis(event: &CGEvent, f: Fields) -> AxisDelta {
    let e = Some(event);
    AxisDelta {
        lines: CGEvent::integer_value_field(e, f.0),
        fixed: CGEvent::double_value_field(e, f.1),
        points: CGEvent::integer_value_field(e, f.2),
    }
}

/// Urutannya penting: mengisi `lines` membuat macOS menghitung ulang dua nilai
/// lain, jadi keduanya diisi sesudahnya supaya scroll halus tidak hilang.
fn write_axis(event: &CGEvent, f: Fields, d: AxisDelta) {
    let e = Some(event);
    CGEvent::set_integer_value_field(e, f.0, d.lines);
    CGEvent::set_double_value_field(e, f.1, d.fixed);
    CGEvent::set_integer_value_field(e, f.2, d.points);
}

fn reverse(event: &CGEvent, settings: ScrollSettings) {
    let int = |f| CGEvent::integer_value_field(Some(event), f);
    let source = source_of(
        int(CGEventField::ScrollWheelEventIsContinuous) != 0,
        int(CGEventField::ScrollWheelEventScrollPhase),
        int(CGEventField::ScrollWheelEventMomentumPhase),
    );
    let (vertical, horizontal) = axes_to_reverse(settings, source);
    if !vertical && !horizontal {
        return;
    }
    let hid_event = hid::HidEvent::of(event);
    for (fields, wanted) in [(VERTICAL, vertical), (HORIZONTAL, horizontal)] {
        if !wanted {
            continue;
        }
        let delta = read_axis(event, fields);
        if !delta.is_zero() {
            write_axis(event, fields, delta.reversed());
        }
        if let Some(h) = &hid_event {
            h.negate(fields.3);
        }
    }
}

/// Event HID di dalam event scroll. Sebagian app (misalnya yang memakai WebKit)
/// membaca nilai dari sini, bukan dari field CGEvent. Fungsinya tidak
/// didokumentasikan Apple, jadi dicari saat berjalan; kalau suatu saat hilang,
/// Docky tetap membalik field CGEvent biasa.
mod hid {
    use super::*;

    const TYPE_SCROLL: u32 = 6;
    pub const SCROLL_X: u32 = TYPE_SCROLL << 16;
    pub const SCROLL_Y: u32 = (TYPE_SCROLL << 16) | 1;

    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    struct Api {
        copy: unsafe extern "C" fn(*const CGEvent) -> *mut c_void,
        get: unsafe extern "C" fn(*const c_void, u32) -> f64,
        set: unsafe extern "C" fn(*const c_void, u32, f64),
    }

    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            let find = |name| symbol(name).map(NonNull::as_ptr);
            let copy = find(c"CGEventCopyIOHIDEvent")?;
            let get = find(c"IOHIDEventGetFloatValue")?;
            let set = find(c"IOHIDEventSetFloatValue")?;
            Some(Api {
                copy: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const CGEvent) -> *mut c_void>(copy),
                get: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, u32) -> f64>(get),
                set: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_void, u32, f64)>(set),
            })
        })
        .as_ref()
    }

    pub struct HidEvent {
        raw: NonNull<c_void>,
        api: &'static Api,
    }

    impl HidEvent {
        pub fn of(event: &CGEvent) -> Option<Self> {
            let api = api()?;
            let raw = NonNull::new(unsafe { (api.copy)(event) })?;
            Some(HidEvent { raw, api })
        }

        pub fn negate(&self, field: u32) {
            unsafe {
                let value = (self.api.get)(self.raw.as_ptr(), field);
                if value != 0.0 {
                    (self.api.set)(self.raw.as_ptr(), field, -value);
                }
            }
        }
    }

    impl Drop for HidEvent {
        fn drop(&mut self) {
            unsafe { CFRelease(self.raw.as_ptr()) }
        }
    }
}

/// Tes di Mac sungguhan (runner CI) dengan event buatan; tidak butuh izin
/// karena tidak ada yang dikirim ke sistem.
#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_graphics::CGScrollEventUnit;

    const ON: ScrollSettings =
        ScrollSettings { enabled: true, mouse: true, trackpad: false, vertical: true, horizontal: true };

    fn wheel(vertical: i32, horizontal: i32) -> CFRetained<CGEvent> {
        CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Line, 2, vertical, horizontal, 0).unwrap()
    }

    #[test]
    fn wheel_event_is_reversed_on_both_axes() {
        let e = wheel(3, -2);
        let (v, h) = (read_axis(&e, VERTICAL), read_axis(&e, HORIZONTAL));
        assert_eq!((v.lines, h.lines), (3, -2));
        reverse(&e, ON);
        assert_eq!(read_axis(&e, VERTICAL), v.reversed());
        assert_eq!(read_axis(&e, HORIZONTAL), h.reversed());
    }

    #[test]
    fn trackpad_event_is_left_alone_until_selected() {
        let e = wheel(3, 0);
        CGEvent::set_integer_value_field(Some(&e), CGEventField::ScrollWheelEventIsContinuous, 1);
        CGEvent::set_integer_value_field(Some(&e), CGEventField::ScrollWheelEventScrollPhase, 2);
        // Nilai piksel yang tidak kelipatan baris, seperti dari trackpad.
        CGEvent::set_integer_value_field(Some(&e), CGEventField::ScrollWheelEventPointDeltaAxis1, 17);
        let before = read_axis(&e, VERTICAL);
        reverse(&e, ON);
        assert_eq!(read_axis(&e, VERTICAL), before);
        reverse(&e, ScrollSettings { trackpad: true, ..ON });
        assert_eq!(read_axis(&e, VERTICAL), before.reversed());
    }

    #[test]
    fn only_the_chosen_axis_changes() {
        let e = wheel(1, 1);
        let h = read_axis(&e, HORIZONTAL);
        reverse(&e, ScrollSettings { horizontal: false, ..ON });
        assert_eq!(read_axis(&e, VERTICAL).lines, -1);
        assert_eq!(read_axis(&e, HORIZONTAL), h);
    }

    #[test]
    fn stays_off_without_touching_the_system() {
        let r = ScrollReverser::start();
        r.set(ScrollSettings::default());
        thread::sleep(Duration::from_millis(100));
        assert_eq!(r.status(), ScrollStatus::Off);
    }
}
