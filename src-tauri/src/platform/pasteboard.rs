//! Clipboard macOS (NSPasteboard) dan app yang sedang di depan.

use docky_core::clipboard::{ClipboardAccess, DOCKY_TYPE};
use objc2::rc::{autoreleasepool, Retained};
use objc2::sel;
use objc2_app_kit::{NSApplicationActivationOptions, NSPasteboard, NSPasteboardTypeString, NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSObjectProtocol, NSString};

use super::macos::run_open;

const PASTE_PANE_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Pasteboard";

/// Buka Privacy & Security → Paste from Other Apps.
pub fn open_clipboard_permission() {
    if let Err(e) = run_open(&[PASTE_PANE_URL]) {
        eprintln!("Docky: Pengaturan macOS tidak bisa dibuka: {e}");
    }
}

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
    use docky_core::clipboard::{may_record, ClipboardSettings};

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

    #[test]
    fn access_can_be_read_on_this_macos() {
        // Clipboard sementara selalu boleh dibaca; yang diuji: selektornya aman dipanggil.
        let p = temporary();
        assert!(p.access().can_read());
        release(p);
    }
}
