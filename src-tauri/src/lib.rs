//! Docky: panel mengambang di tengah layar, ikon menu bar, dan jendela Pengaturan.

mod clipboard;
mod platform;
mod updater;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use docky_core::clipboard::{ClipboardAccess, PasteAccess};
use docky_core::scroll::{InputPane, ScrollStatus};
use docky_core::{
    Engine, EngineError, InstalledApp, LoadedPresets, Preset, Progress, RunSummary, Settings, Storage,
    UndoSummary,
};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;

use clipboard::ClipboardService;
use platform::{ScrollReverser, SystemApps, SystemDock};
use updater::{UpdateState, UpdateStatus};

const PANEL: &str = "panel";
const SETTINGS: &str = "settings";
/// Popover Tambah app sebagai jendela kecil sendiri di atas tombol + panel.
const PICKER: &str = "picker";
const PANEL_WIDTH: f64 = 720.0;

type SysEngine = Engine<SystemApps, SystemDock>;

struct AppState {
    engine: Arc<SysEngine>,
    icons: Mutex<HashMap<String, Option<String>>>,
    /// Panel sudah diseret pengguna: jangan pindahkan lagi ke tengah
    /// sampai pengguna memilih "Kembalikan panel ke tengah".
    panel_moved: AtomicBool,
    /// Tinggi panel terakhir yang diminta (piksel fisik). Dipakai sebagai acuan
    /// tepi bawah, karena ukuran jendela dari sistem bisa belum diperbarui saat
    /// tinggi berubah beberapa kali berturut-turut (popover Tambah app).
    panel_height: Mutex<Option<i32>>,
    /// Tengah dan tepi atas tombol + di layar (poin), untuk meletakkan popover.
    picker_anchor: Mutex<Option<(f64, f64)>>,
    /// Jendela Finder "Telusuri…" sedang terbuka: popover jangan ditutup saat kehilangan fokus.
    picker_browsing: AtomicBool,
}

/// Galat yang dikirim ke tampilan sebagai teks.
#[derive(Debug, Serialize)]
struct CmdError(String);

impl From<EngineError> for CmdError {
    fn from(e: EngineError) -> Self {
        CmdError(e.to_string())
    }
}
impl From<docky_core::store::StoreError> for CmdError {
    fn from(e: docky_core::store::StoreError) -> Self {
        CmdError(e.to_string())
    }
}
impl From<tauri::Error> for CmdError {
    fn from(e: tauri::Error) -> Self {
        CmdError(e.to_string())
    }
}

type CmdResult<T> = Result<T, CmdError>;

fn new_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("p{nanos:x}")
}

fn icon_data_url(path: &str) -> Option<String> {
    // 128 px supaya tetap tajam di layar Retina saat tampil 52-60 pt.
    let png = platform::icon_png(path, 128)?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

// ---- Perintah Tauri ----------------------------------------------------

/// Daftar app terpasang beserta ikonnya.
#[tauri::command]
async fn scan_apps(state: tauri::State<'_, AppState>) -> CmdResult<Vec<InstalledApp>> {
    let mut apps = tauri::async_runtime::spawn_blocking(docky_core::scanner::scan_installed)
        .await
        .map_err(|e| CmdError(e.to_string()))?;
    let mut cache = state.icons.lock().unwrap();
    for app in &mut apps {
        app.icon = cache.entry(app.path.clone()).or_insert_with(|| icon_data_url(&app.path)).clone();
    }
    Ok(apps)
}

#[tauri::command]
fn list_presets(state: tauri::State<'_, AppState>) -> CmdResult<LoadedPresets> {
    Ok(state.engine.storage.load_presets()?)
}

/// Simpan preset baru atau yang diedit. Mengembalikan daftar preset terbaru.
#[tauri::command]
fn save_preset(app: AppHandle, state: tauri::State<'_, AppState>, mut preset: Preset) -> CmdResult<Vec<Preset>> {
    let storage = &state.engine.storage;
    let mut presets = storage.load_presets()?.presets;
    if preset.id.is_empty() {
        preset.id = new_id();
    }
    preset.name = preset.name.trim().to_string();
    if preset.name.is_empty() {
        return Err(CmdError("Nama preset tidak boleh kosong.".into()));
    }
    preset.normalize();
    match presets.iter_mut().find(|p| p.id == preset.id) {
        Some(existing) => *existing = preset,
        None => presets.push(preset),
    }
    storage.save_presets(&presets)?;
    let _ = app.emit("presets-changed", &presets);
    Ok(presets)
}

#[tauri::command]
fn delete_preset(app: AppHandle, state: tauri::State<'_, AppState>, id: String) -> CmdResult<Vec<Preset>> {
    let storage = &state.engine.storage;
    let mut presets = storage.load_presets()?.presets;
    presets.retain(|p| p.id != id);
    storage.save_presets(&presets)?;
    let _ = app.emit("presets-changed", &presets);
    Ok(presets)
}

/// Preset baru dari kondisi sekarang (belum disimpan).
#[tauri::command]
async fn preset_from_current(state: tauri::State<'_, AppState>, name: String) -> CmdResult<Preset> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.preset_from_current(new_id(), name))
        .await
        .map_err(|e| CmdError(e.to_string()))
}

#[tauri::command]
fn get_settings(state: tauri::State<'_, AppState>) -> CmdResult<Settings> {
    Ok(state.engine.storage.load_settings()?)
}

#[tauri::command]
fn save_settings(app: AppHandle, state: tauri::State<'_, AppState>, settings: Settings) -> CmdResult<Settings> {
    let mut settings = settings;
    settings.quit_timeout_ms = settings.quit_timeout_ms.clamp(1_000, 30_000);
    settings.exclusions.sort();
    settings.exclusions.dedup();
    settings.clipboard.normalize();
    let before = state.engine.storage.load_settings()?;
    state.engine.storage.save_settings(&settings)?;
    if before.scroll != settings.scroll {
        app.state::<ScrollReverser>().set(settings.scroll);
    }
    if before.clipboard != settings.clipboard {
        app.state::<ClipboardService>().apply(&settings.clipboard);
    }
    let _ = app.emit("settings-changed", &settings);
    Ok(settings)
}

/// Jalankan preset. Progres dikirim lewat event `run-progress`, satu per langkah.
#[tauri::command]
async fn run_preset(app: AppHandle, state: tauri::State<'_, AppState>, id: String) -> CmdResult<RunSummary> {
    let engine = state.engine.clone();
    if engine.is_busy() {
        return Err(EngineError::Busy.into());
    }
    let preset = engine
        .storage
        .load_presets()?
        .presets
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| CmdError("Preset tidak ditemukan.".into()))?;
    let settings = engine.storage.load_settings()?;
    let emitter = app.clone();
    let summary = tauri::async_runtime::spawn_blocking(move || {
        engine.run_preset(&preset, &settings, &mut |p: Progress| {
            let _ = emitter.emit("run-progress", &p);
        })
    })
    .await
    .map_err(|e| CmdError(e.to_string()))??;
    Ok(summary)
}

#[tauri::command]
async fn undo_last(state: tauri::State<'_, AppState>) -> CmdResult<UndoSummary> {
    let engine = state.engine.clone();
    Ok(tauri::async_runtime::spawn_blocking(move || engine.undo_last())
        .await
        .map_err(|e| CmdError(e.to_string()))??)
}

#[tauri::command]
async fn restore_original_dock(state: tauri::State<'_, AppState>) -> CmdResult<()> {
    let engine = state.engine.clone();
    Ok(tauri::async_runtime::spawn_blocking(move || engine.restore_original_dock())
        .await
        .map_err(|e| CmdError(e.to_string()))??)
}

#[derive(Serialize)]
struct Status {
    busy: bool,
    can_undo: bool,
    version: String,
    has_backup: bool,
    data_dir: String,
}

#[tauri::command]
fn app_status(app: AppHandle, state: tauri::State<'_, AppState>) -> Status {
    let storage = &state.engine.storage;
    Status {
        busy: state.engine.is_busy(),
        can_undo: storage.load_snapshot().ok().flatten().is_some(),
        version: app.package_info().version.to_string(),
        has_backup: storage.has_dock_backup(),
        data_dir: storage.dir().display().to_string(),
    }
}

/// Keadaan balik arah scroll dan clipboard, dibaca berkala oleh Pengaturan
/// karena izin bisa berubah kapan saja di Pengaturan macOS.
#[derive(Serialize)]
struct FeatureStatus {
    scroll: ScrollStatus,
    /// Nama bagian Pengaturan macOS untuk izin scroll dan menempel di versi ini.
    input_pane: InputPane,
    clipboard: ClipboardAccess,
    /// Izin menempel otomatis di semua app.
    can_paste: bool,
    clips: usize,
    shortcut_failed: bool,
}

#[tauri::command(async)]
fn feature_status(scroll: tauri::State<'_, ScrollReverser>, clips: tauri::State<'_, ClipboardService>) -> FeatureStatus {
    FeatureStatus {
        scroll: scroll.status(),
        input_pane: platform::input_pane(),
        clipboard: clips.access(),
        can_paste: platform::paste_access(None) == PasteAccess::All,
        clips: clips.len(),
        shortcut_failed: clips.shortcut_failed(),
    }
}

#[tauri::command]
fn request_input_permission() {
    platform::request_input_permission();
}

#[tauri::command]
fn open_clipboard_permission() {
    platform::open_clipboard_permission();
}

/// Atur tinggi panel sesuai isinya. Panel yang belum diseret tetap di tengah
/// layar; panel yang sudah diseret tetap di tempatnya dengan tepi bawah yang sama.
#[tauri::command]
fn resize_panel(app: AppHandle, state: tauri::State<'_, AppState>, height: f64) -> CmdResult<()> {
    let Some(win) = app.get_webview_window(PANEL) else { return Ok(()) };
    // Tinggi bisa bertambah sampai ~600 pt saat popover Tambah app terbuka di atas panel.
    let height = height.clamp(40.0, 900.0);
    let scale = win.scale_factor()?;
    let new_h = (height * scale).round() as i32;
    let mut last = state.panel_height.lock().unwrap();
    if *last == Some(new_h) {
        return Ok(());
    }
    if state.panel_moved.load(Ordering::SeqCst) {
        // Tepi bawah tetap, panel tumbuh ke atas.
        let pos = win.outer_position()?;
        let old_h = last.unwrap_or(win.outer_size()?.height as i32);
        win.set_size(LogicalSize::new(PANEL_WIDTH, height))?;
        win.set_position(PhysicalPosition::new(pos.x, pos.y + old_h - new_h))?;
    } else {
        win.set_size(LogicalSize::new(PANEL_WIDTH, height))?;
        let width = (PANEL_WIDTH * scale).round() as i32;
        position_panel_sized(&win, width, new_h, false)?;
    }
    *last = Some(new_h);
    Ok(())
}

/// Mulai menyeret panel. Dipanggil saat tombol mouse ditekan di header.
#[tauri::command]
fn start_panel_drag(window: WebviewWindow, state: tauri::State<'_, AppState>) -> CmdResult<()> {
    state.panel_moved.store(true, Ordering::SeqCst);
    window.start_dragging()?;
    Ok(())
}

/// Kembalikan panel ke tempat asalnya, di tengah layar.
#[tauri::command]
fn reset_panel_position(app: AppHandle, state: tauri::State<'_, AppState>) -> CmdResult<()> {
    state.panel_moved.store(false, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window(PANEL) {
        position_panel(&win)?;
    }
    Ok(())
}

#[tauri::command]
fn hide_panel(app: AppHandle) -> CmdResult<()> {
    hide_picker_window(&app);
    if let Some(win) = app.get_webview_window(PANEL) {
        win.hide()?;
    }
    Ok(())
}

/// "Telusuri…": pilih .app lewat jendela Finder, untuk app yang tidak ada di daftar.
#[tauri::command]
async fn pick_app(app: AppHandle) -> CmdResult<Option<InstalledApp>> {
    let dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        dialog
            .dialog()
            .file()
            .set_title("Pilih app")
            .add_filter("App", &["app"])
            .set_directory("/Applications")
            .blocking_pick_file()
    })
    .await
    .map_err(|e| CmdError(e.to_string()))?;
    // Kembalikan fokus ke popover setelah jendela Finder ditutup.
    if let Some(picker) = app.get_webview_window(PICKER) {
        if picker.is_visible().unwrap_or(false) {
            let _ = picker.set_focus();
        }
    }
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else { return Ok(None) };
    let mut found = docky_core::scanner::read_bundle(&path)
        .ok_or_else(|| CmdError(format!("{} bukan app yang bisa dipakai.", path.display())))?;
    found.icon = icon_data_url(&found.path);
    Ok(Some(found))
}

/// Buka popover Tambah app di atas tombol + (koordinat tombol relatif ke panel, dalam poin).
/// Jendela popover mengukur dirinya lalu memanggil `show_picker`.
#[tauri::command]
fn open_picker(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    preset_id: String,
    x: f64,
    y: f64,
    width: f64,
) -> CmdResult<()> {
    let Some(panel) = app.get_webview_window(PANEL) else { return Ok(()) };
    let scale = panel.scale_factor()?;
    let pos = panel.inner_position()?.to_logical::<f64>(scale);
    *state.picker_anchor.lock().unwrap() = Some((pos.x + x + width / 2.0, pos.y + y));
    app.emit_to(PICKER, "picker-open", preset_id)?;
    Ok(())
}

/// Letakkan jendela popover tepat di atas tombol + lalu tampilkan. Mengembalikan
/// jarak tengah tombol dari tepi kiri jendela, untuk posisi panah.
#[tauri::command]
fn show_picker(app: AppHandle, state: tauri::State<'_, AppState>, width: f64, height: f64) -> CmdResult<f64> {
    let Some(win) = app.get_webview_window(PICKER) else { return Ok(width / 2.0) };
    let Some((center, top)) = *state.picker_anchor.lock().unwrap() else { return Ok(width / 2.0) };
    let mut left = center - width / 2.0;
    if let Some(monitor) = app.get_webview_window(PANEL).and_then(|p| p.current_monitor().ok().flatten()) {
        let scale = monitor.scale_factor();
        let area = monitor.work_area();
        let min = area.position.x as f64 / scale + 4.0;
        let max = (area.position.x as f64 + area.size.width as f64) / scale - width - 4.0;
        left = left.min(max).max(min);
    }
    win.set_size(LogicalSize::new(width, height))?;
    // Panah menunjuk tepat ke tepi atas tombol; jendela sedikit menumpang di atasnya.
    win.set_position(tauri::LogicalPosition::new(left, top + 4.0 - height))?;
    win.show()?;
    win.set_focus()?;
    let _ = app.emit_to(PANEL, "picker-opened", ());
    Ok(center - left)
}

#[tauri::command]
fn hide_picker(app: AppHandle) {
    hide_picker_window(&app);
}

#[tauri::command]
fn set_picker_browsing(state: tauri::State<'_, AppState>, on: bool) {
    state.picker_browsing.store(on, Ordering::SeqCst);
}

/// `tab`: bagian yang langsung dibuka, misalnya "clipboard".
#[tauri::command]
fn open_settings(app: AppHandle, tab: Option<String>) -> CmdResult<()> {
    show_settings(&app, tab.as_deref())?;
    Ok(())
}

/// Notifikasi macOS untuk hasil preset, Kembalikan, dan galat. Muncul sebentar
/// di pojok layar lalu hilang, jadi tidak menutupi panel.
#[tauri::command]
fn notify(app: AppHandle, title: String, body: String) {
    let _ = app.notification().builder().title(title).body(body).show();
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn update_status(state: tauri::State<'_, UpdateState>) -> UpdateStatus {
    state.status()
}

/// Cek update sekarang (dari tombol "Periksa update").
#[tauri::command]
async fn check_update(app: AppHandle) -> UpdateStatus {
    updater::check_and_download(&app, false).await
}

/// Pasang update yang sudah diunduh lalu buka ulang Docky.
#[tauri::command]
fn install_update(app: AppHandle, state: tauri::State<'_, AppState>) -> CmdResult<()> {
    if state.engine.is_busy() {
        return Err(CmdError("Tunggu sampai preset selesai berjalan.".into()));
    }
    updater::install_and_restart(&app).map_err(CmdError)
}

// ---- Jendela ----------------------------------------------------------


/// Letakkan panel di tengah layar tempat kursor berada. Area kerja
/// (`work_area`) sudah tidak termasuk dock dan menu bar.
fn position_panel(win: &WebviewWindow) -> tauri::Result<()> {
    let size = win.outer_size()?;
    position_panel_sized(win, size.width as i32, size.height as i32, true)
}

/// Sama dengan `position_panel`, dengan ukuran jendela yang diketahui
/// (ukuran dari sistem bisa tertinggal sesaat setelah `set_size`).
/// `follow_cursor`: pakai layar tempat kursor (saat panel dibuka); kalau tidak,
/// layar tempat panel sekarang (saat tinggi berubah, supaya tidak pindah layar).
fn position_panel_sized(win: &WebviewWindow, width: i32, height: i32, follow_cursor: bool) -> tauri::Result<()> {
    let under_cursor = if follow_cursor {
        win.cursor_position().ok().and_then(|p| win.monitor_from_point(p.x, p.y).ok().flatten())
    } else {
        None
    };
    let monitor = match under_cursor {
        Some(m) => m,
        None => match win.current_monitor()? {
            Some(m) => m,
            None => match win.primary_monitor()? {
                Some(m) => m,
                None => return Ok(()),
            },
        },
    };
    let area = monitor.work_area();
    let x = area.position.x + (area.size.width as i32 - width) / 2;
    let y = area.position.y + (area.size.height as i32 - height) / 2;
    win.set_position(PhysicalPosition::new(x, y))
}

fn hide_picker_window(app: &AppHandle) {
    let Some(win) = app.get_webview_window(PICKER) else { return };
    if win.is_visible().unwrap_or(false) {
        let _ = win.hide();
        let _ = app.emit_to(PICKER, "picker-hidden", ());
        let _ = app.emit_to(PANEL, "picker-closed", ());
    }
}

fn show_panel(app: &AppHandle) {
    let Some(win) = app.get_webview_window(PANEL) else { return };
    let state = app.state::<AppState>();
    // Posisi hasil seretan dipertahankan, kecuali layarnya sudah tidak ada
    // (misalnya monitor kedua dicabut).
    if state.panel_moved.load(Ordering::SeqCst) && win.current_monitor().ok().flatten().is_none() {
        state.panel_moved.store(false, Ordering::SeqCst);
    }
    if !state.panel_moved.load(Ordering::SeqCst) {
        let _ = position_panel(&win);
    }
    let _ = win.show();
    let _ = win.set_focus();
    let _ = app.emit_to(PANEL, "panel-shown", ());
    // Hanya satu yang tampil: panel atau Pengaturan.
    if let Some(settings) = app.get_webview_window(SETTINGS) {
        let _ = settings.close();
    }
}

fn toggle_panel(app: &AppHandle) {
    let Some(win) = app.get_webview_window(PANEL) else { return };
    if win.is_visible().unwrap_or(false) {
        hide_picker_window(app);
        let _ = win.hide();
    } else {
        show_panel(app);
    }
}

/// Buka Pengaturan dan sembunyikan panel; saat Pengaturan ditutup, panel muncul lagi.
fn show_settings(app: &AppHandle, tab: Option<&str>) -> tauri::Result<()> {
    hide_picker_window(app);
    if let Some(panel) = app.get_webview_window(PANEL) {
        let _ = panel.hide();
    }
    if let Some(win) = app.get_webview_window(SETTINGS) {
        if let Some(tab) = tab {
            app.emit_to(SETTINGS, "settings-tab", tab)?;
        }
        win.show()?;
        win.set_focus()?;
        return Ok(());
    }
    let page = tab.map_or("settings.html".to_string(), |t| format!("settings.html#{t}"));
    // Gaya macOS 26: bilah judul menyatu dengan isi, sidebar kaca (Figma S1–S6).
    let builder = WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App(page.into()))
        .title("Pengaturan Docky")
        .inner_size(880.0, 760.0)
        .min_inner_size(780.0, 600.0)
        .theme(Some(tauri::Theme::Light))
        .transparent(true)
        // Seret-ubah-urutan di daftar app memakai drag-and-drop HTML; tanpa ini
        // Tauri menangkapnya sebagai seret-file.
        .disable_drag_drop_handler()
        .effects(EffectsBuilder::new().effect(Effect::Sidebar).state(EffectState::Active).build())
        .center();
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(18.0, 14.0));
    let win = builder.build()?;
    let handle = app.clone();
    win.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            let visible = handle.get_webview_window(PANEL).and_then(|p| p.is_visible().ok()).unwrap_or(true);
            if !visible {
                show_panel(&handle);
            }
        }
    });
    win.set_focus()?;
    Ok(())
}

fn data_dir(app: &AppHandle) -> PathBuf {
    // ~/Library/Application Support/Docky/
    app.path()
        .data_dir()
        .map(|d| d.join("Docky"))
        .unwrap_or_else(|_| std::env::temp_dir().join("Docky"))
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let history = MenuItem::with_id(app, "clipboard", "Riwayat clipboard…", false, None::<&str>)?;
    app.state::<ClipboardService>().set_tray_item(history.clone());
    let settings = MenuItem::with_id(app, "settings", "Pengaturan…", true, None::<&str>)?;
    let original = MenuItem::with_id(app, "original", "Dock asli", true, None::<&str>)?;
    let update = MenuItem::with_id(app, "update", "Periksa update", true, None::<&str>)?;
    app.state::<UpdateState>().set_tray_item(update.clone());
    let quit = MenuItem::with_id(app, "quit", "Keluar Docky", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&history, &settings, &original, &sep, &update, &sep2, &quit])?;

    TrayIconBuilder::with_id("docky")
        .icon(tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .icon_as_template(true)
        .tooltip("Docky")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "clipboard" => clipboard::open(app),
            "settings" => {
                let _ = show_settings(app, None);
            }
            "original" => {
                // Minta konfirmasi di panel sebelum memulihkan.
                let _ = app.emit_to(PANEL, "confirm-restore-original", ());
                show_panel(app);
            }
            "update" => {
                let busy = app.state::<AppState>().engine.is_busy();
                if app.state::<UpdateState>().is_ready() && !busy {
                    if let Err(e) = updater::install_and_restart(app) {
                        eprintln!("Docky: {e}");
                    }
                } else {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        updater::check_and_download(&app, true).await;
                    });
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                toggle_panel(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(UpdateState::default())
        .setup(|app| {
            // Tanpa ikon di dock: Docky hanya muncul di menu bar.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let dir = data_dir(&handle);
            let self_id = app.config().identifier.clone();
            let engine = Engine::new(SystemApps, SystemDock { work_dir: dir.clone() }, Storage::new(dir), self_id);
            // Cadangan dock asli disimpan sekali, saat Docky pertama dipakai.
            if let Err(e) = engine.ensure_dock_backup() {
                eprintln!("Docky: cadangan dock belum bisa dibuat: {e}");
            }
            let settings = engine.storage.load_settings().unwrap_or_default();
            app.manage(ClipboardService::start(handle.clone(), engine.storage.clone()));
            app.manage(ScrollReverser::start());
            app.manage(AppState {
                engine: Arc::new(engine),
                icons: Mutex::new(HashMap::new()),
                panel_moved: AtomicBool::new(false),
                panel_height: Mutex::new(None),
                picker_anchor: Mutex::new(None),
                picker_browsing: AtomicBool::new(false),
            });

            // Popover Tambah app tertutup saat pengguna mengklik di luarnya,
            // kecuali selama jendela Finder "Telusuri…" terbuka.
            if let Some(picker) = app.get_webview_window(PICKER) {
                let h = handle.clone();
                picker.on_window_event(move |event| {
                    if let tauri::WindowEvent::Focused(false) = event {
                        if !h.state::<AppState>().picker_browsing.load(Ordering::SeqCst) {
                            hide_picker_window(&h);
                        }
                    }
                });
            }

            build_tray(&handle)?;
            // Keduanya mati sampai pengguna menyalakannya di Pengaturan.
            handle.state::<ScrollReverser>().set(settings.scroll);
            handle.state::<ClipboardService>().apply(&settings.clipboard);
            // Docky hanya terhubung ke internet untuk mengecek update.
            updater::spawn_background_checks(handle.clone());

            // Tampilkan panel saat pertama kali dibuka, supaya pengguna tahu Docky ada di mana.
            if let Some(win) = app.get_webview_window(PANEL) {
                position_panel(&win)?;
                win.show()?;
                win.set_focus()?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            scan_apps,
            list_presets,
            save_preset,
            delete_preset,
            preset_from_current,
            get_settings,
            save_settings,
            run_preset,
            undo_last,
            restore_original_dock,
            app_status,
            resize_panel,
            start_panel_drag,
            reset_panel_position,
            hide_panel,
            open_settings,
            pick_app,
            open_picker,
            show_picker,
            hide_picker,
            set_picker_browsing,
            quit_app,
            notify,
            update_status,
            check_update,
            install_update,
            feature_status,
            request_input_permission,
            open_clipboard_permission,
            clipboard::open_clipboard,
            clipboard::clipboard_ready,
            clipboard::hide_clipboard,
            clipboard::clipboard_search,
            clipboard::clipboard_thumbnail,
            clipboard::clipboard_can_paste,
            clipboard::clipboard_use,
            clipboard::clipboard_toggle_pin,
            clipboard::clipboard_remove,
            clipboard::clipboard_clear,
        ])
        .build(tauri::generate_context!())
        .expect("Docky gagal dijalankan")
        .run(|_app, _event| {
            // Docky dibuka lagi (dari Applications, Spotlight, atau Launchpad) saat
            // masih berjalan di menu bar: tampilkan panelnya, jangan diam saja.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_panel(_app);
            }
        });
}
