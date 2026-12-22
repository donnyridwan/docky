//! Riwayat clipboard: memantau salinan baru, menyimpannya, dan jendela kecil
//! untuk mencari dan memakainya lagi. Aturan apa yang boleh dicatat ada di
//! `docky_core::clipboard`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, Thread};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use docky_core::clipboard::{may_record, prefers_image, ClipHistory, ClipView, ClipboardAccess, ClipboardSettings, PasteAccess};
use docky_core::Storage;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::platform::{keys_released, paste_access, send_paste, thumbnail_png, FrontApp, SystemPasteboard};
use crate::{position_panel, CmdError, CmdResult};

pub const WINDOW: &str = "clipboard";
const WIDTH: f64 = 440.0;
const HEIGHT: f64 = 480.0;

/// macOS tidak memberi tahu saat clipboard berubah, jadi nomor perubahannya dicek berkala.
const POLL_EVERY: Duration = Duration::from_millis(500);
const RETRY_ACCESS_EVERY: Duration = Duration::from_secs(2);
/// Jeda setelah clipboard berubah, supaya app sumber selesai menulis isi dan penandanya.
const SETTLE: Duration = Duration::from_millis(80);
/// Batas menunggu tombol dilepas, lalu app tujuan benar-benar di depan. Lewat dari
/// ini tidak ada yang ditempel; isinya tetap ada di clipboard.
const PASTE_WAIT: Duration = Duration::from_secs(1);
/// Jeda setelah app tujuan di depan, supaya jendelanya sempat menerima fokus lagi.
const FOCUS_SETTLE: Duration = Duration::from_millis(60);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

struct Inner {
    app: AppHandle,
    storage: Storage,
    settings: Mutex<ClipboardSettings>,
    history: Mutex<ClipHistory>,
    access: Mutex<ClipboardAccess>,
    /// Satu pembaca/penulis clipboard dalam satu waktu.
    pasteboard: Mutex<()>,
    shortcut_failed: AtomicBool,
    /// Satu gambar dibuka dalam satu waktu: tangkapan layar 5K memakan sekitar 60 MB saat dibuka.
    thumbnail: Mutex<()>,
    /// Satu penulisan ke disk dalam satu waktu.
    disk: Mutex<()>,
    /// App lain yang terakhir terlihat di depan.
    last_front: Mutex<Option<FrontApp>>,
    /// App yang di depan sebelum jendela riwayat dibuka, untuk mengembalikan fokus.
    previous: Mutex<Option<FrontApp>>,
    tray_item: Mutex<Option<MenuItem<Wry>>>,
}

pub struct ClipboardService {
    inner: Arc<Inner>,
    monitor: Thread,
}

impl ClipboardService {
    /// Mulai layanan. Selama fitur mati, clipboard tidak pernah dibaca.
    pub fn start(app: AppHandle, storage: Storage) -> Self {
        let clips = storage.load_clips().unwrap_or_else(|e| {
            eprintln!("Docky: riwayat clipboard tidak bisa dibaca: {e}");
            Vec::new()
        });
        let inner = Arc::new(Inner {
            app,
            storage,
            settings: Mutex::new(ClipboardSettings::default()),
            history: Mutex::new(ClipHistory::from_clips(clips)),
            access: Mutex::new(ClipboardAccess::NotAsked),
            pasteboard: Mutex::new(()),
            shortcut_failed: AtomicBool::new(false),
            thumbnail: Mutex::new(()),
            disk: Mutex::new(()),
            last_front: Mutex::new(None),
            previous: Mutex::new(None),
            tray_item: Mutex::new(None),
        });
        let worker = inner.clone();
        let handle = thread::Builder::new()
            .name("docky-clipboard".into())
            .spawn(move || monitor(worker))
            .expect("thread clipboard");
        ClipboardService { inner, monitor: handle.thread().clone() }
    }

    /// Terapkan pengaturan: hidup/mati, jumlah, simpan ke disk, dan shortcut.
    pub fn apply(&self, settings: &ClipboardSettings) {
        let previous = std::mem::replace(&mut *self.inner.settings.lock().unwrap(), settings.clone());
        if previous != *settings {
            self.inner.history.lock().unwrap().trim(settings.max_items);
            self.inner.save();
            self.inner.changed();
        }
        self.register_shortcut(settings);
        if let Some(item) = self.inner.tray_item.lock().unwrap().as_ref() {
            let _ = item.set_enabled(settings.enabled);
        }
        if !settings.enabled {
            hide(&self.inner.app, false);
        }
        self.monitor.unpark();
    }

    fn register_shortcut(&self, settings: &ClipboardSettings) {
        let shortcuts = self.inner.app.global_shortcut();
        let _ = shortcuts.unregister_all();
        let wanted = settings.shortcut.as_deref().filter(|_| settings.enabled);
        let failed = wanted.is_some_and(|s| {
            shortcuts
                .on_shortcut(s, |app, _, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle(app);
                    }
                })
                .inspect_err(|e| eprintln!("Docky: shortcut {s} tidak bisa dipakai: {e}"))
                .is_err()
        });
        self.inner.shortcut_failed.store(failed, Ordering::Relaxed);
    }

    pub fn set_tray_item(&self, item: MenuItem<Wry>) {
        *self.inner.tray_item.lock().unwrap() = Some(item);
    }

    pub fn access(&self) -> ClipboardAccess {
        *self.inner.access.lock().unwrap()
    }

    pub fn shortcut_failed(&self) -> bool {
        self.inner.shortcut_failed.load(Ordering::Relaxed)
    }

    pub fn len(&self) -> usize {
        self.inner.history.lock().unwrap().len()
    }
}

impl Inner {
    /// Tulis yang memang harus ada di disk (lihat `ClipHistory::to_save`).
    fn save(&self) {
        // `persist` dibaca setelah giliran menulis didapat, supaya penulisan lama tidak
        // menimpa hasil penulisan sesudah "Simpan setelah Docky ditutup" dimatikan.
        let _turn = self.disk.lock().unwrap();
        let persist = self.settings.lock().unwrap().persist;
        let clips = self.history.lock().unwrap().to_save(persist);
        if let Err(e) = self.storage.save_clips(clips) {
            eprintln!("Docky: riwayat clipboard tidak tersimpan: {e}");
        }
    }

    fn changed(&self) {
        let _ = self.app.emit("clipboard-changed", ());
    }
}

fn monitor(inner: Arc<Inner>) {
    // `None`: isi clipboard sekarang belum diketahui. Yang disalin sebelum fitur
    // dinyalakan atau sebelum izin diberikan tidak ikut dicatat.
    let mut seen: Option<isize> = None;
    let mut probed = false;
    loop {
        let settings = inner.settings.lock().unwrap().clone();
        if !settings.enabled {
            seen = None;
            thread::park();
            continue;
        }
        let pasteboard = SystemPasteboard::general();
        let mut access = pasteboard.access();
        if access == ClipboardAccess::NotAsked && !probed {
            // Baca sekali lalu buang, supaya pertanyaan izin dari macOS (kalau ada)
            // muncul saat pengguna baru menyalakan fitur, bukan di tengah kerja.
            probed = true;
            let _guard = inner.pasteboard.lock().unwrap();
            let _ = pasteboard.text();
            access = pasteboard.access();
        }
        *inner.access.lock().unwrap() = access;
        if !access.can_read() {
            seen = None;
            thread::park_timeout(RETRY_ACCESS_EVERY);
            continue;
        }
        if record_new(&inner, &pasteboard, &settings, &mut seen) {
            if settings.persist {
                inner.save();
            }
            inner.changed();
        }
        thread::park_timeout(POLL_EVERY);
    }
}

/// Catat isi clipboard kalau berganti sejak pengecekan terakhir. `true` kalau ada yang dicatat.
fn record_new(
    inner: &Inner,
    pasteboard: &SystemPasteboard,
    settings: &ClipboardSettings,
    seen: &mut Option<isize>,
) -> bool {
    let front = FrontApp::current();
    // Salinan ini dibuat di antara pengecekan sebelumnya dan sekarang, jadi sumbernya
    // app yang di depan waktu itu atau yang sekarang.
    let earlier = match &front {
        Some(f) if !f.is_docky() => inner.last_front.lock().unwrap().replace(f.clone()),
        _ => inner.last_front.lock().unwrap().clone(),
    };
    let before = seen.replace(pasteboard.change_count());
    if before.is_none() || before == *seen {
        return false;
    }
    thread::sleep(SETTLE);

    let guard = inner.pasteboard.lock().unwrap();
    let count = pasteboard.change_count();
    *seen = Some(count);
    let candidates = [earlier, front];
    let sources: Vec<String> = candidates.iter().flatten().filter_map(FrontApp::bundle_id).collect();
    // Tipe datanya dulu: isi yang ditandai rahasia tidak pernah dibaca.
    let types = pasteboard.types();
    if !may_record(&types, &sources, settings) {
        return false;
    }
    let text = pasteboard.text();
    let image = if prefers_image(text.as_deref(), &types) { pasteboard.image() } else { None };
    if pasteboard.change_count() != count {
        // Berganti saat dibaca: isi ini bisa jadi bukan milik tipe yang tadi dicek.
        *seen = before;
        return false;
    }
    // Penanda rahasia bisa ditambahkan belakangan tanpa mengubah nomor perubahan.
    if !may_record(&pasteboard.types(), &sources, settings) {
        return false;
    }
    drop(guard);
    let image = image.and_then(|i| i.into_png());
    let name = candidates.into_iter().flatten().next().and_then(|s| s.name());
    let mut history = inner.history.lock().unwrap();
    match (image, text) {
        (Some(png), _) => history.record_image(png, name, now(), settings.max_items),
        (None, Some(text)) => history.record(text, name, now(), settings.max_items),
        (None, None) => false,
    }
}

// ---- Jendela riwayat ----------------------------------------------------

/// Buka riwayat, atau tutup kalau sedang terbuka.
pub fn toggle(app: &AppHandle) {
    match app.get_webview_window(WINDOW) {
        Some(win) if win.is_visible().unwrap_or(false) => hide(app, true),
        _ => open(app),
    }
}

/// Buka riwayat. Halamannya memuat isi dulu, lalu memanggil `clipboard_ready`.
pub fn open(app: &AppHandle) {
    let service = app.state::<ClipboardService>();
    if !service.inner.settings.lock().unwrap().enabled {
        return;
    }
    // Dibuka dari panel: Docky sendiri yang di depan, jadi pakai app sebelumnya.
    let previous = FrontApp::current()
        .filter(|a| !a.is_docky())
        .or_else(|| service.inner.last_front.lock().unwrap().clone());
    *service.inner.previous.lock().unwrap() = previous;
    if app.get_webview_window(WINDOW).is_some() {
        let _ = app.emit_to(WINDOW, "clipboard-open", ());
        return;
    }
    let built = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("clipboard.html".into()))
        .title("Riwayat clipboard")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        // Tampil di Space tempat pengguna sedang bekerja.
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .visible(false)
        .accept_first_mouse(true)
        .theme(Some(tauri::Theme::Light))
        .build();
    match built {
        Ok(win) => {
            let handle = app.clone();
            win.on_window_event(move |event| {
                // Klik di luar menutup riwayat; fokus dibiarkan di tempat yang diklik.
                if let tauri::WindowEvent::Focused(false) = event {
                    hide(&handle, false);
                }
            });
        }
        Err(e) => eprintln!("Docky: jendela riwayat clipboard tidak bisa dibuka: {e}"),
    }
}

fn hide(app: &AppHandle, restore_focus: bool) {
    let previous = close(app);
    if let (true, Some(previous)) = (restore_focus, previous) {
        previous.activate();
    }
}

/// Sembunyikan jendela dan kembalikan app yang di depan sebelumnya.
fn close(app: &AppHandle) -> Option<FrontApp> {
    // Diambil sebelum jendela disembunyikan: kehilangan fokus memanggil fungsi ini lagi.
    let previous = app.state::<ClipboardService>().inner.previous.lock().unwrap().take();
    if let Some(win) = app.get_webview_window(WINDOW) {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        }
    }
    previous
}

/// Tunggu sampai `ready` benar. `false` kalau batas waktunya lewat.
fn wait_until(ready: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + PASTE_WAIT;
    while !ready() {
        if Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Kembali ke `target` lalu tempel di sana. ⌘V hanya dikirim kalau app itu yang di
/// depan dan clipboard masih berisi yang dipilih (`count`), supaya tidak ada yang
/// tertempel di tempat lain.
fn paste_into(app: &AppHandle, target: FrontApp, access: PasteAccess, count: isize) -> tauri::Result<()> {
    let released = wait_until(keys_released);
    let next = target.clone();
    app.run_on_main_thread(move || next.activate())?;
    if !released || !wait_until(|| target.is_front()) {
        return Ok(());
    }
    thread::sleep(FOCUS_SETTLE);
    app.run_on_main_thread(move || {
        if target.is_front() && SystemPasteboard::general().change_count() == count {
            send_paste(&target, access);
        }
    })
}

// ---- Perintah Tauri -----------------------------------------------------

/// Dari menu panel: panel ditutup supaya tidak menutupi app yang akan ditempeli.
#[tauri::command]
pub fn open_clipboard(app: AppHandle) {
    open(&app);
    let _ = crate::hide_panel(app);
}

/// Isi jendela sudah siap: letakkan di tengah layar tempat kursor, lalu tampilkan.
#[tauri::command]
pub fn clipboard_ready(app: AppHandle) -> CmdResult<()> {
    if let Some(win) = app.get_webview_window(WINDOW) {
        position_panel(&win)?;
        win.show()?;
        win.set_focus()?;
    }
    Ok(())
}

#[tauri::command]
pub fn hide_clipboard(app: AppHandle) {
    hide(&app, true);
}

#[tauri::command(async)]
pub fn clipboard_search(state: tauri::State<'_, ClipboardService>, query: String) -> Vec<ClipView> {
    state.inner.history.lock().unwrap().search(&query)
}

/// Gambar kecil untuk satu baris riwayat, sebagai data URL. Dua kali ukuran
/// tampilnya supaya tajam di layar Retina.
#[tauri::command(async)]
pub fn clipboard_thumbnail(state: tauri::State<'_, ClipboardService>, id: u64) -> Option<String> {
    let png = state.inner.history.lock().unwrap().get(id)?.image.as_ref()?.png.clone();
    let _turn = state.inner.thumbnail.lock().unwrap();
    let small = thumbnail_png(&png, 640, 168)?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(small)))
}

/// Return bisa langsung menempel ke app yang tadi di depan? Kalau tidak, hanya menyalin.
#[tauri::command(async)]
pub fn clipboard_can_paste(state: tauri::State<'_, ClipboardService>) -> bool {
    let target = state.inner.previous.lock().unwrap().clone();
    target.is_some_and(|t| paste_access(Some(&t)) != PasteAccess::Denied)
}

/// Salin lagi teks atau gambar dari riwayat, tutup jendela, kembali ke app
/// sebelumnya, dan tempel di sana kalau diizinkan macOS.
#[tauri::command(async)]
pub fn clipboard_use(app: AppHandle, state: tauri::State<'_, ClipboardService>, id: u64) -> CmdResult<()> {
    let inner = &state.inner;
    let clip = inner.history.lock().unwrap().get(id).cloned();
    let clip = clip.ok_or_else(|| CmdError("Salinan ini sudah tidak ada di riwayat.".into()))?;
    let written = {
        let _guard = inner.pasteboard.lock().unwrap();
        let pasteboard = SystemPasteboard::general();
        match &clip.image {
            Some(image) => pasteboard.write_image(&image.png),
            None => pasteboard.write_text(&clip.text),
        }
        .then(|| pasteboard.change_count())
    };
    let count = written.ok_or_else(|| CmdError("Isinya tidak bisa disalin ke clipboard.".into()))?;
    let (send, closed) = mpsc::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = send.send(close(&handle));
    })?;
    if let Ok(Some(target)) = closed.recv() {
        match paste_access(Some(&target)) {
            PasteAccess::Denied => app.run_on_main_thread(move || target.activate())?,
            access => paste_into(&app, target, access, count)?,
        }
    }
    inner.history.lock().unwrap().touch(id, now());
    inner.save();
    Ok(())
}

fn edit(state: &ClipboardService, change: impl FnOnce(&mut ClipHistory, usize)) {
    let max_items = state.inner.settings.lock().unwrap().max_items;
    change(&mut state.inner.history.lock().unwrap(), max_items);
    state.inner.save();
    state.inner.changed();
}

#[tauri::command(async)]
pub fn clipboard_toggle_pin(state: tauri::State<'_, ClipboardService>, id: u64) {
    edit(&state, |h, max| h.toggle_pin(id, max));
}

#[tauri::command(async)]
pub fn clipboard_remove(state: tauri::State<'_, ClipboardService>, id: u64) {
    edit(&state, |h, _| h.remove(id));
}

/// Hapus riwayat; yang disematkan tetap ada.
#[tauri::command(async)]
pub fn clipboard_clear(state: tauri::State<'_, ClipboardService>) {
    edit(&state, |h, _| h.clear_unpinned());
}
