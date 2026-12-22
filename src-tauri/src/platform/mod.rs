//! Implementasi sistem. Docky hanya berjalan di macOS; di OS lain disediakan
//! versi kosong supaya kode tetap bisa dikompilasi untuk pengembangan tampilan.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod paste;
#[cfg(target_os = "macos")]
mod pasteboard;
#[cfg(target_os = "macos")]
mod scroll;
#[cfg(target_os = "macos")]
pub use macos::{icon_png, thumbnail_png, MacApps as SystemApps, MacDock as SystemDock};
#[cfg(target_os = "macos")]
pub use paste::{keys_released, paste_access, send_paste};
#[cfg(target_os = "macos")]
pub use pasteboard::{open_clipboard_permission, FrontApp, SystemPasteboard};
#[cfg(target_os = "macos")]
pub use scroll::{input_pane, request_input_permission, ScrollReverser};

#[cfg(not(target_os = "macos"))]
mod unsupported {
    use docky_core::clipboard::{ClipboardAccess, PasteAccess};
    use docky_core::scroll::{InputPane, ScrollSettings, ScrollStatus};
    use docky_core::{AppController, DockManager, RunningApp};

    const MSG: &str = "Docky hanya berjalan di macOS.";

    pub struct SystemApps;
    impl AppController for SystemApps {
        fn running_apps(&self) -> Vec<RunningApp> {
            Vec::new()
        }
        fn request_quit(&self, _: &str) {}
        fn is_running(&self, _: &str) -> bool {
            false
        }
        fn open(&self, _: &str) -> Result<(), String> {
            Err(MSG.into())
        }
        fn open_fresh(&self, _: &str) -> Result<(), String> {
            Err(MSG.into())
        }
        fn app_path(&self, _: &str) -> Option<String> {
            None
        }
    }

    pub struct SystemDock {
        pub work_dir: std::path::PathBuf,
    }
    impl DockManager for SystemDock {
        fn read(&self) -> Result<Vec<u8>, String> {
            Err(MSG.into())
        }
        fn write(&self, _: &[u8]) -> Result<(), String> {
            Err(MSG.into())
        }
        fn restart(&self) -> Result<(), String> {
            Err(MSG.into())
        }
    }

    pub fn icon_png(_: &str, _: isize) -> Option<Vec<u8>> {
        None
    }

    pub fn thumbnail_png(_: &[u8], _: isize, _: isize) -> Option<Vec<u8>> {
        None
    }

    pub struct ScrollReverser;
    impl ScrollReverser {
        pub fn start() -> Self {
            ScrollReverser
        }
        pub fn set(&self, _: ScrollSettings) {}
        pub fn status(&self) -> ScrollStatus {
            ScrollStatus::Off
        }
    }

    pub fn input_pane() -> InputPane {
        InputPane::Accessibility
    }
    pub fn request_input_permission() {}
    pub fn open_clipboard_permission() {}
    pub fn paste_access(_: Option<&FrontApp>) -> PasteAccess {
        PasteAccess::Denied
    }
    pub fn keys_released() -> bool {
        true
    }
    pub fn send_paste(_: &FrontApp, _: PasteAccess) {}

    #[derive(Clone)]
    pub struct FrontApp;
    impl FrontApp {
        pub fn current() -> Option<Self> {
            None
        }
        pub fn bundle_id(&self) -> Option<String> {
            None
        }
        pub fn name(&self) -> Option<String> {
            None
        }
        pub fn is_docky(&self) -> bool {
            false
        }
        pub fn is_front(&self) -> bool {
            false
        }
        pub fn activate(&self) {}
    }

    pub struct RawImage;
    impl RawImage {
        pub fn into_png(self) -> Option<Vec<u8>> {
            None
        }
    }

    pub struct SystemPasteboard;
    impl SystemPasteboard {
        pub fn general() -> Self {
            SystemPasteboard
        }
        pub fn access(&self) -> ClipboardAccess {
            ClipboardAccess::Denied
        }
        pub fn change_count(&self) -> isize {
            0
        }
        pub fn types(&self) -> Vec<String> {
            Vec::new()
        }
        pub fn text(&self) -> Option<String> {
            None
        }
        pub fn write_text(&self, _: &str) -> bool {
            false
        }
        pub fn image(&self) -> Option<RawImage> {
            None
        }
        pub fn write_image(&self, _: &[u8]) -> bool {
            false
        }
    }
}
#[cfg(not(target_os = "macos"))]
pub use unsupported::*;
