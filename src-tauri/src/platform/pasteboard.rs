//! Clipboard macOS (NSPasteboard) dan app yang sedang di depan.

use docky_core::clipboard::{image_fits, ClipboardAccess, DOCKY_TYPE, MAX_IMAGE_BYTES};
use objc2::rc::{autoreleasepool, Retained};
use objc2::sel;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardTypePNG,
    NSPasteboardTypeString, NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{NSData, NSDictionary, NSObjectProtocol, NSString};

use super::macos::run_open;

const PASTE_PANE_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Pasteboard";

/// Buka Privacy & Security → Paste from Other Apps.
pub fn open_clipboard_permission() {
    if let Err(e) = run_open(&[PASTE_PANE_URL]) {
        eprintln!("Docky: Pengaturan macOS tidak bisa dibuka: {e}");
    }
}

/// Format gambar selain PNG yang dipakai app saat menyalin.
const OTHER_IMAGE_TYPES: &[&str] = &["public.tiff", "public.jpeg"];
/// TIFF di clipboard biasanya tidak dikompresi, jadi batasnya lebih longgar dari hasil PNG-nya.
const MAX_SOURCE_BYTES: usize = 300_000_000;

pub struct SystemPasteboard(Retained<NSPasteboard>);

impl SystemPasteboard {
    pub fn general() -> Self {
        SystemPasteboard(NSPasteboard::generalPasteboard())
    }

    /// Izin membaca clipboard. Sebelum macOS 15.4 tidak ada izin seperti ini.
    pub fn access(&self) -> ClipboardAccess {
        if self.0.respondsToSelector(sel!(accessBehavior)) {
            ClipboardAccess::from_raw(self.0.accessBehavior().0)
        } else {
            ClipboardAccess::Allowed
        }
    }

    /// Naik setiap kali isi clipboard berganti. Tidak membaca isinya.
    pub fn change_count(&self) -> isize {
        self.0.changeCount()
    }

    pub fn types(&self) -> Vec<String> {
        autoreleasepool(|_| {
            self.0.types().map(|t| t.iter().map(|s| s.to_string()).collect()).unwrap_or_default()
        })
    }

    pub fn text(&self) -> Option<String> {
        autoreleasepool(|_| self.0.stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string()))
    }

    /// Ambil data gambar apa adanya. Pengubahan ke PNG terpisah (`RawImage::into_png`)
    /// karena bisa lama, dan clipboard bisa berganti selama itu.
    pub fn image(&self) -> Option<RawImage> {
        autoreleasepool(|_| {
            if let Some(png) = self.0.dataForType(unsafe { NSPasteboardTypePNG }) {
                return (png.len() <= MAX_IMAGE_BYTES).then(|| RawImage::Png(png.to_vec()));
            }
            let data = OTHER_IMAGE_TYPES.iter().find_map(|t| self.0.dataForType(&NSString::from_str(t)))?;
            (data.len() <= MAX_SOURCE_BYTES).then(|| RawImage::Other(data.to_vec()))
        })
    }

    /// Tulis gambar dari riwayat, dengan penanda yang sama seperti `write_text`.
    pub fn write_image(&self, png: &[u8]) -> bool {
        autoreleasepool(|_| {
            self.0.clearContents();
            let ok = self.0.setData_forType(Some(&NSData::with_bytes(png)), unsafe { NSPasteboardTypePNG });
            self.0.setString_forType(&NSString::from_str(""), &NSString::from_str(DOCKY_TYPE));
            ok
        })
    }

    /// Tulis teks dari riwayat, dengan penanda supaya tidak dicatat sebagai salinan baru.
    pub fn write_text(&self, text: &str) -> bool {
        autoreleasepool(|_| {
            self.0.clearContents();
            let ok = self.0.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
            self.0.setString_forType(&NSString::from_str(""), &NSString::from_str(DOCKY_TYPE));
            ok
        })
    }
}

/// Data gambar dari clipboard.
pub enum RawImage {
    Png(Vec<u8>),
    /// TIFF atau JPEG.
    Other(Vec<u8>),
}

impl RawImage {
    pub fn into_png(self) -> Option<Vec<u8>> {
        let data = match self {
            RawImage::Png(png) => return Some(png),
            RawImage::Other(data) => data,
        };
        autoreleasepool(|_| {
            let rep = NSBitmapImageRep::imageRepWithData(&NSData::from_vec(data))?;
            if !image_fits(rep.pixelsWide().max(0) as u64, rep.pixelsHigh().max(0) as u64) {
                return None;
            }
            let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
            (png.len() <= MAX_IMAGE_BYTES).then(|| png.to_vec())
        })
    }
}

/// App yang sedang di depan.
#[derive(Clone)]
pub struct FrontApp(Retained<NSRunningApplication>);

impl FrontApp {
    pub fn current() -> Option<Self> {
        autoreleasepool(|_| NSWorkspace::sharedWorkspace().frontmostApplication().map(FrontApp))
    }

    pub fn bundle_id(&self) -> Option<String> {
        self.0.bundleIdentifier().map(|s| s.to_string())
    }

    pub fn name(&self) -> Option<String> {
        self.0.localizedName().map(|s| s.to_string())
    }

    pub fn is_docky(&self) -> bool {
        self.0 == NSRunningApplication::currentApplication()
    }

    pub fn pid(&self) -> i32 {
        self.0.processIdentifier()
    }

    /// App ini yang sekarang menerima ketikan.
    pub fn is_front(&self) -> bool {
        self.0.isActive() && FrontApp::current().is_some_and(|front| front.0 == self.0)
    }

    /// Kembalikan fokus ke app ini.
    pub fn activate(&self) {
        if self.0.isTerminated() {
            return;
        }
        let options = NSApplicationActivationOptions::empty();
        // macOS 14+: app yang aktif menyerahkan fokus secara eksplisit.
        if self.0.respondsToSelector(sel!(activateFromApplication:options:)) {
            let me = NSRunningApplication::currentApplication();
            self.0.activateFromApplication_options(&me, options);
        } else {
            self.0.activateWithOptions(options);
        }
    }
}

/// Tes di Mac sungguhan (runner CI) dengan clipboard sementara, bukan clipboard umum.
#[cfg(test)]
mod tests {
    use super::*;
    use docky_core::clipboard::{may_record, png_size, ClipboardSettings};

    fn temporary() -> SystemPasteboard {
        SystemPasteboard(NSPasteboard::pasteboardWithUniqueName())
    }

    fn release(p: SystemPasteboard) {
        let _: () = unsafe { objc2::msg_send![&*p.0, releaseGlobally] };
    }

    #[test]
    fn text_round_trip_carries_docky_marker() {
        let p = temporary();
        let before = p.change_count();
        assert!(p.write_text("halo 🙂\nbaris dua"));
        assert_ne!(p.change_count(), before);
        assert_eq!(p.text().as_deref(), Some("halo 🙂\nbaris dua"));
        let on = ClipboardSettings { enabled: true, ..Default::default() };
        assert!(!may_record(&p.types(), &[], &on), "tulisan Docky sendiri tidak dicatat lagi");
        release(p);
    }

    #[test]
    fn concealed_marker_from_password_managers_is_seen() {
        let p = temporary();
        p.0.clearContents();
        p.0.setString_forType(&NSString::from_str("rahasia"), unsafe { NSPasteboardTypeString });
        let on = ClipboardSettings { enabled: true, ..Default::default() };
        assert!(may_record(&p.types(), &[], &on));
        p.0.setString_forType(&NSString::from_str(""), &NSString::from_str("org.nspasteboard.ConcealedType"));
        assert!(!may_record(&p.types(), &[], &on));
        release(p);
    }

    const ICON: &[u8] = include_bytes!("../../icons/128x128.png");

    #[test]
    fn image_round_trip_keeps_the_png_and_marker() {
        let p = temporary();
        assert!(p.image().is_none());
        assert!(p.write_image(ICON));
        assert_eq!(p.image().unwrap().into_png().as_deref(), Some(ICON));
        let on = ClipboardSettings { enabled: true, ..Default::default() };
        assert!(!may_record(&p.types(), &[], &on), "tulisan Docky sendiri tidak dicatat lagi");
        release(p);
    }

    #[test]
    fn tiff_from_other_apps_becomes_png() {
        let p = temporary();
        let rep = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(ICON)).unwrap();
        let tiff = rep.TIFFRepresentation().unwrap();
        p.0.clearContents();
        p.0.setData_forType(Some(&tiff), &NSString::from_str("public.tiff"));
        assert_eq!(png_size(&p.image().unwrap().into_png().unwrap()), Some((128, 128)));
        release(p);
    }

    #[test]
    fn thumbnail_fits_and_keeps_proportions() {
        let small = crate::platform::thumbnail_png(ICON, 200, 32).unwrap();
        assert_eq!(png_size(&small), Some((32, 32)));
        let same = crate::platform::thumbnail_png(ICON, 1000, 1000).unwrap();
        assert_eq!(png_size(&same), Some((128, 128)));
    }

    #[test]
    fn access_can_be_read_on_this_macos() {
        // Clipboard sementara selalu boleh dibaca; yang diuji: selektornya aman dipanggil.
        let p = temporary();
        assert!(p.access().can_read());
        release(p);
    }
}
