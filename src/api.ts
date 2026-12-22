// Jembatan ke Rust lewat Tauri command. Di luar Tauri (misalnya `npm run dev`
// di browser biasa) dipakai data contoh, supaya tampilan bisa dikembangkan tanpa Mac.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type PresetMode = "clean" | "dock_only" | "brutal";

export interface PresetApp {
  bundle_id: string;
  name: string;
  order: number;
  auto_open: boolean;
}

export interface Preset {
  id: string;
  name: string;
  mode: PresetMode;
  apps: PresetApp[];
}

export interface LoadedPresets {
  presets: Preset[];
  warning?: string;
}

export interface InstalledApp {
  bundle_id: string;
  name: string;
  path: string;
  icon?: string;
}

export interface Settings {
  exclusions: string[];
  quit_timeout_ms: number;
  welcome_seen: boolean;
  selected_preset: string | null;
  scroll: ScrollSettings;
  clipboard: ClipboardSettings;
}

export interface ScrollSettings {
  enabled: boolean;
  mouse: boolean;
  trackpad: boolean;
  vertical: boolean;
  horizontal: boolean;
}

export interface ClipboardSettings {
  enabled: boolean;
  max_items: number;
  persist: boolean;
  shortcut: string | null;
  ignored_apps: string[];
}

/** Satu baris riwayat clipboard; `preview` hanya potongan awal teksnya. */
export interface ClipView {
  id: number;
  preview: string;
  chars: number;
  /** Lebar dan tinggi, kalau yang disalin gambar. */
  image: [number, number] | null;
  copied_at: number;
  source: string | null;
  pinned: boolean;
}

export interface FeatureStatus {
  scroll: "off" | "active" | "needs_permission" | "blocked";
  input_pane: "accessibility" | "device_control" | "protection_override";
  clipboard: "allowed" | "not_asked" | "asks" | "denied";
  /** Izin menempel otomatis di semua app. */
  can_paste: boolean;
  clips: number;
  shortcut_failed: boolean;
}

/** Shortcut yang bisa dipilih, sama dengan SHORTCUTS di clipboard.rs. */
export const SHORTCUTS: { value: string; label: string }[] = [
  { value: "Shift+Command+V", label: "⇧⌘V" },
  { value: "Control+Command+V", label: "⌃⌘V" },
  { value: "Control+Option+V", label: "⌃⌥V" },
];

export type Step = "snapshot" | "close_apps" | "wait_for_quit" | "replace_dock" | "open_apps";

export interface Progress {
  step: Step;
  index: number;
  total: number;
  status: "started" | "done" | "failed";
  label: string;
  detail?: string;
}

export interface RunSummary {
  preset_name: string;
  mode: PresetMode;
  closed: string[];
  opened: string[];
  still_running: string[];
  open_failed: string[];
  missing: string[];
  dock_changed: boolean;
  dock_error?: string;
  duration_ms: number;
}

export interface UndoSummary {
  dock_restored: boolean;
  reopened: string[];
  open_failed: string[];
}

export interface Status {
  busy: boolean;
  can_undo: boolean;
  version: string;
  has_backup: boolean;
  data_dir: string;
}

export type UpdateStatus =
  | { state: "idle" | "checking" | "up_to_date" }
  | { state: "downloading"; version: string; percent: number | null }
  | { state: "ready"; version: string; notes: string | null }
  | { state: "error"; message: string };

/** Urutan mode di menu, dengan penjelasan singkat. */
export const MODES: { mode: PresetMode; short: string; hint: string }[] = [
  {
    mode: "clean",
    short: "Tutup app di luar preset",
    hint: "Tutup app di luar preset, ganti dock, lalu buka app yang buka otomatis.",
  },
  {
    mode: "brutal",
    short: "Tutup semua app, buka ulang dari awal",
    hint: "Tutup semua app termasuk browser, lalu buka ulang dari awal hanya yang buka otomatis.",
  },
  { mode: "dock_only", short: "Hanya ganti isi dock", hint: "Hanya ganti isi dock. Tidak ada app yang ditutup atau dibuka." },
];

/** Pemisah di dock disimpan sebagai "app" berawalan ini (lihat model.rs). */
export const SPACER_PREFIX = "docky.spacer.";
export const isSpacer = (bundleId: string) => bundleId.startsWith(SPACER_PREFIX);
export function newSpacer(order: number): PresetApp {
  const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
  return { bundle_id: SPACER_PREFIX + id, name: "Pemisah", order, auto_open: false };
}

/** App preset diurutkan sesuai dock. */
export const sortedApps = (p: Preset) => p.apps.slice().sort((a, b) => a.order - b.order);

/** Susun ulang nomor urut 1..n. */
export const renumber = (apps: PresetApp[]) => apps.map((a, i) => ({ ...a, order: i + 1 }));

/** Warna titik mode di tab preset (Figma K1). */
export const MODE_DOT: Record<PresetMode, string> = { clean: "#0088ff", brutal: "#f26a2e", dock_only: "#8e8e93" };

export const MODE_LABEL: Record<PresetMode, string> = {
  clean: "Bersih total",
  brutal: "Bersih brutal",
  dock_only: "Ganti dock saja",
};

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Gabungkan nama: "A", "A dan B", "A, B, dan C". */
export function joinNames(names: string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  if (names.length === 2) return `${names[0]} dan ${names[1]}`;
  return `${names.slice(0, -1).join(", ")}, dan ${names[names.length - 1]}`;
}

/** Kalimat ringkasan, sama dengan RunSummary::sentence di Rust. */
export function summarySentence(s: RunSummary): string {
  const parts: string[] = [];
  if (s.mode === "clean") parts.push(`${s.closed.length} app ditutup, ${s.opened.length} dibuka.`);
  else if (s.mode === "brutal") parts.push(`${s.closed.length} app ditutup, ${s.opened.length} dibuka ulang dari awal.`);
  else if (s.dock_changed) parts.push("Dock sudah diganti.");
  if (s.still_running.length)
    parts.push(`${joinNames(s.still_running)} masih terbuka karena ada pekerjaan belum disimpan.`);
  if (s.missing.length) parts.push(`${joinNames(s.missing)} tidak ditemukan dan dilewati.`);
  if (s.open_failed.length) parts.push(`${joinNames(s.open_failed)} gagal dibuka.`);
  if (s.dock_error) parts.push(`Dock tidak diubah: ${s.dock_error}`);
  return parts.join(" ");
}

export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

// ---- Perintah ---------------------------------------------------------

export const api = {
  scanApps: () => call<InstalledApp[]>("scan_apps"),
  listPresets: () => call<LoadedPresets>("list_presets"),
  savePreset: (preset: Preset) => call<Preset[]>("save_preset", { preset }),
  deletePreset: (id: string) => call<Preset[]>("delete_preset", { id }),
  presetFromCurrent: (name: string) => call<Preset>("preset_from_current", { name }),
  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) => call<Settings>("save_settings", { settings }),
  runPreset: (id: string) => call<RunSummary>("run_preset", { id }),
  undoLast: () => call<UndoSummary>("undo_last"),
  restoreOriginalDock: () => call<void>("restore_original_dock"),
  status: () => call<Status>("app_status"),
  resizePanel: (height: number) => call<void>("resize_panel", { height }),
  startPanelDrag: () => call<void>("start_panel_drag"),
  resetPanelPosition: () => call<void>("reset_panel_position"),
  hidePanel: () => call<void>("hide_panel"),
  /** `tab`: bagian yang langsung dibuka, misalnya "clipboard". */
  openSettings: (tab?: string) => call<void>("open_settings", { tab }),
  pickApp: () => call<InstalledApp | null>("pick_app"),
  openPicker: (presetId: string, x: number, y: number, width: number) =>
    call<void>("open_picker", { presetId, x, y, width }),
  showPicker: (width: number, height: number) => call<number>("show_picker", { width, height }),
  hidePicker: () => call<void>("hide_picker"),
  setPickerBrowsing: (on: boolean) => call<void>("set_picker_browsing", { on }),
  quit: () => call<void>("quit_app"),
  notify: (title: string, body: string) => call<void>("notify", { title, body }),
  updateStatus: () => call<UpdateStatus>("update_status"),
  checkUpdate: () => call<UpdateStatus>("check_update"),
  installUpdate: () => call<void>("install_update"),
  featureStatus: () => call<FeatureStatus>("feature_status"),
  requestInputPermission: () => call<void>("request_input_permission"),
  openClipboardPermission: () => call<void>("open_clipboard_permission"),
  openClipboard: () => call<void>("open_clipboard"),
  clipboardReady: () => call<void>("clipboard_ready"),
  hideClipboard: () => call<void>("hide_clipboard"),
  clipboardSearch: (query: string) => call<ClipView[]>("clipboard_search", { query }),
  clipboardThumbnail: (id: number) => call<string | null>("clipboard_thumbnail", { id }),
  /** Return langsung menempel ke app sebelumnya, atau hanya menyalin karena izinnya belum ada. */
  clipboardCanPaste: () => call<boolean>("clipboard_can_paste"),
  clipboardUse: (id: number) => call<void>("clipboard_use", { id }),
  clipboardTogglePin: (id: number) => call<void>("clipboard_toggle_pin", { id }),
  clipboardRemove: (id: number) => call<void>("clipboard_remove", { id }),
  clipboardClear: () => call<void>("clipboard_clear"),
};

export function on<T>(event: string, handler: (payload: T) => void): () => void {
  if (!isTauri) return mockOn(event, handler as (p: unknown) => void);
  let unlisten: UnlistenFn | undefined;
  let cancelled = false;
  listen<T>(event, (e) => handler(e.payload)).then((u) => {
    if (cancelled) u();
    else unlisten = u;
  });
  return () => {
    cancelled = true;
    unlisten?.();
  };
}

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri) return invoke<T>(cmd, args);
  return mock(cmd, args) as Promise<T>;
}

// ---- Data contoh untuk browser ----------------------------------------

const mockListeners = new Map<string, Set<(p: unknown) => void>>();

function mockOn(event: string, handler: (p: unknown) => void) {
  if (!mockListeners.has(event)) mockListeners.set(event, new Set());
  mockListeners.get(event)!.add(handler);
  return () => mockListeners.get(event)?.delete(handler);
}

function mockEmit(event: string, payload: unknown) {
  mockListeners.get(event)?.forEach((h) => h(payload));
}

const demoApps: InstalledApp[] = [
  ["com.anthropic.claudefordesktop", "Claude"],
  ["com.figma.Desktop", "Figma"],
  ["com.tinyspeck.slackmacgap", "Slack"],
  ["notion.id", "Notion"],
  ["com.linear", "Linear"],
  ["com.apple.Safari", "Safari"],
  ["com.apple.Music", "Music"],
  ["com.spotify.client", "Spotify"],
  ["com.apple.TextEdit", "TextEdit"],
  ["com.microsoft.VSCode", "Visual Studio Code"],
].map(([bundle_id, name]) => ({ bundle_id, name, path: `/Applications/${name}.app` }));

const pa = (bundle_id: string, name: string, order: number, auto_open: boolean): PresetApp => ({
  bundle_id,
  name,
  order,
  auto_open,
});

let demoPresets: Preset[] = [
  {
    id: "kerja",
    name: "Kerja",
    mode: "clean",
    apps: [
      pa("com.anthropic.claudefordesktop", "Claude", 1, true),
      pa("com.figma.Desktop", "Figma", 2, true),
      pa("com.tinyspeck.slackmacgap", "Slack", 3, true),
      pa("notion.id", "Notion", 4, false),
      pa("com.linear", "Linear", 5, false),
    ],
  },
  { id: "desain", name: "Desain", mode: "clean", apps: [pa("com.figma.Desktop", "Figma", 1, true)] },
  { id: "santai", name: "Santai", mode: "dock_only", apps: [pa("com.spotify.client", "Spotify", 1, true)] },
  { id: "menulis", name: "Menulis", mode: "clean", apps: [pa("notion.id", "Notion", 1, true)] },
];

let demoSettings: Settings = {
  exclusions: ["com.1password.1password"],
  quit_timeout_ms: 5000,
  welcome_seen: new URLSearchParams(location.search).get("welcome") !== "1",
  selected_preset: "kerja",
  scroll: { enabled: false, mouse: true, trackpad: false, vertical: true, horizontal: true },
  clipboard: {
    enabled: false,
    max_items: 100,
    persist: false,
    shortcut: "Shift+Command+V",
    ignored_apps: ["com.1password.1password", "com.apple.Passwords", "com.bitwarden.desktop"],
  },
};

// `?izin=scroll`, `?izin=clipboard`, dan `?izin=tempel` menampilkan keadaan "izin belum ada" untuk pratinjau.
const demoMissing = new URLSearchParams(location.search).get("izin");
const minutesAgo = (m: number) => Math.floor(Date.now() / 1000) - m * 60;
let demoClips: ClipView[] = (
  [
    ["Jl. Asia Afrika No. 8, Bandung", 2880, "Notes", true],
    ["#0088FF", 1, "Figma", false],
    ["Rapat dipindah ke jam 2 siang ya, link-nya tetap sama.", 6, "Slack", false],
    ["https://v2.tauri.app/start/", 24, "Safari", false],
    ["npm run typecheck\nnpm run build\ncargo test", 75, "Visual Studio Code", false],
    ["Halo,\n\nTerima kasih sudah mengirim revisinya. Kami cek dulu dan kabari paling lambat besok sore supaya bisa langsung lanjut ke tahap berikutnya.", 190, "Mail", false],
  ] as [string, number, string, boolean][]
).map(([preview, ago, source, pinned], i) => ({
  id: i + 1,
  preview,
  chars: preview.length,
  image: null,
  copied_at: minutesAgo(ago),
  source,
  pinned,
}));
demoClips.splice(2, 0, { id: 99, preview: "", chars: 0, image: [1440, 600], copied_at: minutesAgo(3), source: "CleanShot X", pinned: false });
const demoImage = `data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="403" height="168"><rect width="403" height="168" fill="#dbe5f5"/><rect x="40" y="36" width="323" height="96" rx="12" fill="#fff"/><circle cx="84" cy="84" r="22" fill="#0088ff"/></svg>',
)}`;

let demoCanUndo = false;
// `?update=1` menampilkan keadaan "update siap" untuk pratinjau.
let demoUpdate: UpdateStatus =
  new URLSearchParams(location.search).get("update") === "1"
    ? { state: "ready", version: "0.2.0", notes: null }
    : { state: "idle" };
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function mock(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
  switch (cmd) {
    case "scan_apps":
      return demoApps;
    case "list_presets":
      return { presets: demoPresets };
    case "save_preset": {
      const p = structuredClone(args.preset as Preset);
      if (!p.id) p.id = `p${Date.now().toString(16)}`;
      p.apps.sort((a, b) => a.order - b.order).forEach((a, i) => (a.order = i + 1));
      const i = demoPresets.findIndex((x) => x.id === p.id);
      demoPresets = i >= 0 ? demoPresets.map((x) => (x.id === p.id ? p : x)) : [...demoPresets, p];
      mockEmit("presets-changed", demoPresets);
      return demoPresets;
    }
    case "delete_preset":
      demoPresets = demoPresets.filter((p) => p.id !== args.id);
      mockEmit("presets-changed", demoPresets);
      return demoPresets;
    case "preset_from_current":
      return {
        id: `p${Date.now().toString(16)}`,
        name: args.name,
        mode: "clean",
        apps: [pa("com.apple.Safari", "Safari", 1, true), pa("notion.id", "Notion", 2, false)],
      };
    case "get_settings":
      return demoSettings;
    case "save_settings":
      demoSettings = args.settings as Settings;
      mockEmit("settings-changed", demoSettings);
      return demoSettings;
    case "run_preset": {
      const preset = demoPresets.find((p) => p.id === args.id)!;
      const steps: [Step, string][] =
        preset.mode !== "dock_only"
          ? [
              ["snapshot", "Memotret kondisi sekarang"],
              ["close_apps", "Menutup app di luar preset"],
              ["wait_for_quit", "Menunggu app menutup diri"],
              ["replace_dock", "Mengganti isi dock"],
              ["open_apps", "Membuka app"],
            ]
          : [
              ["snapshot", "Memotret kondisi sekarang"],
              ["replace_dock", "Mengganti isi dock"],
            ];
      for (const [i, [step, label]] of steps.entries()) {
        mockEmit("run-progress", { step, index: i + 1, total: steps.length, status: "started", label });
        await sleep(450);
        mockEmit("run-progress", { step, index: i + 1, total: steps.length, status: "done", label });
      }
      demoCanUndo = true;
      return {
        preset_name: preset.name,
        mode: preset.mode,
        closed: preset.mode !== "dock_only" ? ["Safari", "Music", "Spotify", "TextEdit"] : [],
        opened: preset.mode !== "dock_only" ? ["Claude", "Slack"] : [],
        still_running: preset.mode !== "dock_only" ? ["Figma"] : [],
        open_failed: [],
        missing: [],
        dock_changed: true,
        duration_ms: 2400,
      } satisfies RunSummary;
    }
    case "undo_last":
      demoCanUndo = false;
      return { dock_restored: true, reopened: ["Safari", "Music", "Spotify"], open_failed: [] };
    case "restore_original_dock":
      await sleep(400);
      return undefined;
    case "app_status":
      return {
        busy: false,
        can_undo: demoCanUndo,
        version: "0.1.0",
        has_backup: true,
        data_dir: "~/Library/Application Support/Docky",
      };
    case "update_status":
      return demoUpdate;
    case "check_update":
      await sleep(600);
      demoUpdate = { state: "ready", version: "0.2.0", notes: null };
      mockEmit("update-status", demoUpdate);
      return demoUpdate;
    case "install_update":
      return undefined;
    case "feature_status":
      return {
        scroll: !demoSettings.scroll.enabled ? "off" : demoMissing === "scroll" ? "needs_permission" : "active",
        input_pane: "protection_override",
        clipboard: demoMissing === "clipboard" ? "asks" : "allowed",
        can_paste: demoMissing !== "tempel",
        clips: demoClips.length,
        shortcut_failed: false,
      } satisfies FeatureStatus;
    case "clipboard_search": {
      const words = String(args.query).replace("×", "x").toLowerCase().split(/\s+/).filter(Boolean);
      return demoClips
        .filter((c) => words.every((w) => `${c.image ? `gambar ${c.image.join("x")} ${c.image.join(" x ")}` : c.preview} ${c.source}`.toLowerCase().includes(w)))
        .sort((a, b) => Number(b.pinned) - Number(a.pinned));
    }
    case "clipboard_can_paste":
      return demoMissing !== "tempel";
    case "clipboard_thumbnail":
      return demoImage;
    case "clipboard_toggle_pin":
      demoClips = demoClips.map((c) => (c.id === args.id ? { ...c, pinned: !c.pinned } : c));
      return mockEmit("clipboard-changed", null);
    case "clipboard_remove":
      demoClips = demoClips.filter((c) => c.id !== args.id);
      return mockEmit("clipboard-changed", null);
    case "clipboard_clear":
      demoClips = demoClips.filter((c) => c.pinned);
      return mockEmit("clipboard-changed", null);
    case "show_picker":
      return (args.width as number) / 2;
    case "pick_app":
      return { bundle_id: "com.apple.Notes", name: "Notes", path: "/System/Applications/Notes.app" };
    case "notify":
      console.info(`[notifikasi] ${args.title}: ${args.body}`);
      return undefined;
    default:
      return undefined;
  }
}
