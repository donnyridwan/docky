//! Menempel ke app lain dengan mengirim ⌘V. Izinnya sama dengan izin untuk
//! membalik arah scroll (lihat `InputPane`).

use docky_core::clipboard::PasteAccess;
use objc2_app_kit::NSEvent;
use objc2_core_foundation::{CFDictionary, CFRetained, CFString};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGKeyCode,
};

use super::scroll::{is_trusted, symbol, trusted_with};
use super::FrontApp;

const KEY_V: CGKeyCode = 9;
const KEY_RETURN: CGKeyCode = 36;
const KEY_ENTER: CGKeyCode = 76;
/// Kode tombol huruf dan tanda baca, sebelum Return dan tombol khusus lainnya.
const TYPING_KEYS: std::ops::Range<CGKeyCode> = 0..51;
/// Penanda ⌘ sebelah kiri; sebagian app hanya mengenali ⌘ kalau ini ikut diisi.
const LEFT_COMMAND: u64 = 0x8;

/// Boleh mengirim ⌘V ke app ini?
///
/// Mulai macOS 27.3 izin bisa diberikan untuk app tertentu saja, dan ⌘V ke app
/// lain dibuang tanpa galat. Pilihan pengecekannya belum ada di macOS sebelumnya,
/// jadi dicari saat berjalan.
pub fn paste_access(target: Option<&FrontApp>) -> PasteAccess {
    let trusted = is_trusted();
    let Some(option) = constant(c"kAXTrustedCheckOptionTargetBundleIdentifier").filter(|_| trusted) else {
        return PasteAccess::from_checks(trusted, None, false);
    };
    let may_control = |app: &CFString| {
        trusted_with(CFDictionary::<CFString, CFString>::from_slices(&[option], &[app]).as_opaque())
    };
    let all = constant(c"kAXTrustedCheckTargetAllApplications").is_some_and(may_control);
    let this = target.and_then(FrontApp::bundle_id).is_some_and(|id| may_control(&CFString::from_str(&id)));
    PasteAccess::from_checks(trusted, Some(all), this)
}

/// Konstanta `CFString` dari sistem, kalau ada di versi macOS ini.
fn constant(name: &std::ffi::CStr) -> Option<&'static CFString> {
    unsafe { symbol(name)?.cast::<Option<&'static CFString>>().as_ptr().read() }
}

/// ⌘, ⇧, ⌃, ⌥, dan Return sudah dilepas. Return yang masih ditekan bisa berulang
/// di app tujuan, misalnya mengirim pesan yang belum selesai.
pub fn keys_released() -> bool {
    let state = CGEventSourceStateID::CombinedSessionState;
    let modifiers =
        CGEventFlags::MaskCommand | CGEventFlags::MaskShift | CGEventFlags::MaskControl | CGEventFlags::MaskAlternate;
    !CGEventSource::flags_state(state).intersects(modifiers)
        && !CGEventSource::key_state(state, KEY_RETURN)
        && !CGEventSource::key_state(state, KEY_ENTER)
}

/// Kirim ⌘V. Dipanggil di main thread, setelah app tujuan dipastikan di depan.
pub fn send_paste(target: &FrontApp, access: PasteAccess) {
    let key = key_for_v();
    for down in [true, false] {
        let Some(event) = command_key(key, down) else { return };
        match access {
            PasteAccess::Denied => return,
            // Izin per app: event yang dikirim ke seluruh sistem dibuang macOS.
            PasteAccess::ThisApp => CGEvent::post_to_pid(target.pid(), Some(&event)),
            PasteAccess::All => CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&event)),
        }
    }
}

fn command_key(key: CGKeyCode, down: bool) -> Option<CFRetained<CGEvent>> {
    // Sumber sendiri, supaya tombol yang sedang ditekan pengguna tidak ikut terbawa.
    let source = CGEventSource::new(CGEventSourceStateID::Private);
    let event = CGEvent::new_keyboard_event(source.as_deref(), key, down)?;
    let flags = CGEventFlags::from_bits_retain(CGEventFlags::MaskCommand.bits() | LEFT_COMMAND);
    CGEvent::set_flags(Some(&event), flags);
    Some(event)
}

/// Tombol yang menghasilkan ⌘V di tata letak keyboard sekarang. Di Dvorak,
/// misalnya, letak V di QWERTY adalah K, jadi yang terkirim ⌘K.
fn key_for_v() -> CGKeyCode {
    let types_v = |key: &CGKeyCode| {
        command_key(*key, true)
            .and_then(|e| NSEvent::eventWithCGEvent(&e))
            .and_then(|e| e.characters())
            .is_some_and(|c| c.to_string().eq_ignore_ascii_case("v"))
    };
    std::iter::once(KEY_V).chain(TYPING_KEYS).find(types_v).unwrap_or(KEY_V)
}

/// Tes di Mac sungguhan (runner CI); tidak ada yang dikirim ke sistem.
#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_graphics::CGEventField;

    #[test]
    fn paste_event_is_command_v_only() {
        let e = command_key(KEY_V, true).unwrap();
        assert_eq!(CGEvent::integer_value_field(Some(&e), CGEventField::KeyboardEventKeycode), KEY_V as i64);
        let flags = CGEvent::flags(Some(&e));
        assert!(flags.contains(CGEventFlags::MaskCommand));
        assert!(!flags.intersects(CGEventFlags::MaskShift | CGEventFlags::MaskControl | CGEventFlags::MaskAlternate));
    }

    #[test]
    fn checks_are_safe_on_this_macos() {
        assert!(constant(c"kAXTrustedCheckOptionPrompt").is_some());
        assert!(constant(c"kDockyTidakAda").is_none());
        let _ = paste_access(None);
        let _ = paste_access(FrontApp::current().as_ref());
        assert!(keys_released());
    }
}
