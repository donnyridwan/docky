import { useCallback, useEffect, useState } from "react";
import { api, SHORTCUTS, type ClipboardSettings, type FeatureStatus, type InstalledApp, type ScrollSettings } from "../api";
import { AddAppPopover } from "../components/AddAppPopover";
import { AppTile } from "../components/AppTile";
import { Icon } from "../components/Icon";
import type { useInstalledApps, useSettings } from "../hooks";

type SettingsHook = ReturnType<typeof useSettings>;

/** Izin bisa berubah di Pengaturan macOS kapan saja, jadi dibaca berkala selama bagian ini terbuka. */
function useFeatureStatus() {
  const [status, setStatus] = useState<FeatureStatus | null>(null);
  useEffect(() => {
    const read = () => api.featureStatus().then(setStatus).catch(() => {});
    read();
    const t = setInterval(read, 1000);
    return () => clearInterval(t);
  }, []);
  return status;
}

function SwitchRow({
  title,
  desc,
  checked,
  disabled,
  onChange,
}: {
  title: string;
  desc?: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <div className={`row tall${disabled ? " dimmed" : ""}`}>
      <div className="row-text">
        <span className="row-title">{title}</span>
        {desc && <span className="row-desc">{desc}</span>}
      </div>
      <button className="switch" role="switch" aria-checked={checked} aria-label={title} disabled={disabled} onClick={() => onChange(!checked)} />
    </div>
  );
}

/** Kotak "izin belum ada": judul, langkah, dan tombol ke Pengaturan macOS. */
function PermissionBox({ title, steps, note, action }: { title: string; steps: React.ReactNode[]; note?: string; action: () => void }) {
  return (
    <div className="permission" role="status">
      <Icon name="warning" size={18} className="warn" />
      <div className="row-text">
        <span className="row-title">{title}</span>
        <ol>
          {steps.map((s, i) => (
            <li key={i}>{s}</li>
          ))}
        </ol>
        {note && <span className="row-desc">{note}</span>}
      </div>
      <button className="capsule primary" onClick={action}>
        Buka Pengaturan macOS
      </button>
    </div>
  );
}

// ---- Izin input (scroll dan menempel otomatis) --------------------------

const PANE_NAME: Record<FeatureStatus["input_pane"], string> = {
  accessibility: "Accessibility",
  device_control: "Device Control and Data Access",
  protection_override: "System & App Protection Override",
};

/** `some`: cukup diizinkan untuk sebagian app (hanya ada di macOS 27.3+). */
function inputSteps(pane: FeatureStatus["input_pane"], some: boolean): React.ReactNode[] {
  const where = (
    <>
      Buka <b>Privacy &amp; Security → {PANE_NAME[pane]}</b>.
    </>
  );
  if (pane !== "protection_override") {
    return [where, "Nyalakan Docky di daftar itu. Kalau belum ada, tambahkan lewat tombol +."];
  }
  return [
    where,
    "Klik + lalu pilih Docky.",
    some ? (
      <>
        Pilih <b>Override System Protections</b> untuk semua app, atau <b>Choose Apps</b> untuk app tertentu saja.
      </>
    ) : (
      <>
        Pilih <b>Override System Protections</b>. Pilihan “Choose Apps” tidak cukup untuk scroll.
      </>
    ),
    "Setujui peringatannya, lalu klik Allow.",
  ];
}

const READD =
  "Kalau Docky sudah ada di daftar tapi tetap begini, hapus dengan tombol − lalu tambahkan lagi; ini bisa terjadi setelah Docky di-update.";

// ---- Scroll ------------------------------------------------------------

export function ScrollPane({ settingsHook: { settings, save } }: { settingsHook: SettingsHook }) {
  const status = useFeatureStatus();
  if (!settings) return null;
  const s = settings.scroll;
  const set = (change: Partial<ScrollSettings>) => save({ ...settings, scroll: { ...s, ...change } });
  const missing = s.enabled && status && (status.scroll === "needs_permission" || status.scroll === "blocked");
  const nothing = s.enabled && ((!s.mouse && !s.trackpad) || (!s.vertical && !s.horizontal));

  return (
    <>
      <div className="content-bar" data-tauri-drag-region>
        <h1 className="bar-title">Scroll</h1>
      </div>
      <div className="content-body" key="scroll">
        <p className="lead">Balik arah scroll untuk mouse tanpa mengubah trackpad, atau sebaliknya.</p>

        <section className="section">
          <div className="group">
            <SwitchRow
              title="Balik arah scroll"
              desc={
                nothing
                  ? "Belum ada yang dibalik. Pilih minimal satu perangkat dan satu arah."
                  : s.enabled && status?.scroll === "active"
                    ? "Aktif."
                    : "Arahnya dibalik dari yang diatur di Pengaturan macOS."
              }
              checked={s.enabled}
              onChange={(enabled) => {
                set({ enabled });
              }}
            />
          </div>
          {missing && (
            <PermissionBox
              title={status.scroll === "blocked" ? "Izin yang diberikan belum cukup" : "Docky butuh izin dari macOS"}
              steps={inputSteps(status.input_pane, false)}
              note={`Peringatan macOS menyebut akses yang luas. Docky hanya menerima event scroll, tidak membaca ketikan atau isi layar. ${READD}`}
              action={() => api.requestInputPermission()}
            />
          )}
        </section>

        <section className="section">
          <div className="section-head">Perangkat</div>
          <div className="group">
            <SwitchRow title="Mouse" desc="Mouse dengan roda scroll." checked={s.mouse} disabled={!s.enabled} onChange={(mouse) => set({ mouse })} />
            <SwitchRow
              title="Trackpad dan Magic Mouse"
              desc="macOS mengirim scroll keduanya dengan cara yang sama, jadi pengaturannya digabung."
              checked={s.trackpad}
              disabled={!s.enabled}
              onChange={(trackpad) => set({ trackpad })}
            />
          </div>
        </section>

        <section className="section">
          <div className="section-head">Arah yang dibalik</div>
          <div className="group">
            <SwitchRow title="Naik dan turun" checked={s.vertical} disabled={!s.enabled} onChange={(vertical) => set({ vertical })} />
            <SwitchRow title="Kiri dan kanan" checked={s.horizontal} disabled={!s.enabled} onChange={(horizontal) => set({ horizontal })} />
          </div>
        </section>
      </div>
    </>
  );
}

// ---- Clipboard ---------------------------------------------------------

const LIMITS = [50, 100, 200, 500];

export function ClipboardPane({
  installed: { apps, byId, known },
  settingsHook: { settings, save },
  container,
}: {
  installed: ReturnType<typeof useInstalledApps>;
  settingsHook: SettingsHook;
  container: HTMLElement | null;
}) {
  const status = useFeatureStatus();
  const [adding, setAdding] = useState(false);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [confirm, setConfirm] = useState(false);
  const close = useCallback(() => setAdding(false), []);
  if (!settings) return null;
  const c = settings.clipboard;
  const set = (change: Partial<ClipboardSettings>) => save({ ...settings, clipboard: { ...c, ...change } });
  const missing = c.enabled && (status?.clipboard === "asks" || status?.clipboard === "denied");
  const shortcut = SHORTCUTS.find((s) => s.value === c.shortcut)?.label;

  return (
    <>
      <div className="content-bar" data-tauri-drag-region>
        <h1 className="bar-title">Clipboard</h1>
      </div>
      <div className="content-body" key="clipboard">
        <p className="lead">Simpan teks dan gambar yang kamu salin, lalu cari dan pakai lagi. Riwayat tidak pernah dikirim ke internet.</p>

        <section className="section">
          <div className="group">
            <SwitchRow
              title="Catat riwayat clipboard"
              desc={
                c.enabled
                  ? `Buka riwayat ${shortcut ? `dengan ${shortcut} atau ` : ""}dari menu ⋯ dan ikon Docky di menu bar.`
                  : "Selama mati, Docky tidak membaca clipboard sama sekali."
              }
              checked={c.enabled}
              onChange={(enabled) => set({ enabled })}
            />
            <div className={`row tall${c.enabled ? "" : " dimmed"}`}>
              <div className="row-text">
                <span className="row-title">Shortcut</span>
                <span className={`row-desc${status?.shortcut_failed ? " bad" : ""}`}>
                  {status?.shortcut_failed ? "Shortcut ini tidak bisa dipakai. Pilih yang lain." : "Berlaku di semua app, menggantikan fungsi shortcut itu di sana."}
                </span>
              </div>
              <select
                className="select"
                aria-label="Shortcut riwayat clipboard"
                disabled={!c.enabled}
                value={c.shortcut ?? ""}
                onChange={(e) => set({ shortcut: e.target.value || null })}
              >
                {SHORTCUTS.map((s) => (
                  <option key={s.value} value={s.value}>
                    {s.label}
                  </option>
                ))}
                <option value="">Tanpa shortcut</option>
              </select>
            </div>
          </div>
          {missing && (
            <PermissionBox
              title="Docky belum boleh membaca clipboard"
              steps={[
                <>
                  Buka <b>Privacy &amp; Security → Paste from Other Apps</b>.
                </>,
                "Atur Docky ke pilihan yang selalu mengizinkan.",
              ]}
              note="Sampai diizinkan, tidak ada yang dicatat."
              action={() => api.openClipboardPermission()}
            />
          )}
          {c.enabled && !missing && status && !status.can_paste && (
            <PermissionBox
              title="Izinkan Docky menempel otomatis"
              steps={inputSteps(status.input_pane, true)}
              note={`Izinnya sama dengan izin untuk Scroll. Tanpa izin ini, Return hanya menyalin dan kamu menempel sendiri dengan ⌘V. Docky hanya mengirim ⌘V, tidak membaca ketikan atau isi layar. ${READD}`}
              action={() => api.requestInputPermission()}
            />
          )}
        </section>

        <section className="section">
          <div className="section-head">Penyimpanan</div>
          <div className="group">
            <div className={`row tall${c.enabled ? "" : " dimmed"}`}>
              <div className="row-text">
                <span className="row-title">Jumlah maksimal</span>
                <span className="row-desc">Yang paling lama dihapus otomatis. Yang disematkan tidak ikut dihitung. Semua gambar dibatasi total 100 MB.</span>
              </div>
              <select
                className="select"
                aria-label="Jumlah maksimal riwayat"
                disabled={!c.enabled}
                value={c.max_items}
                onChange={(e) => set({ max_items: Number(e.target.value) })}
              >
                {[...new Set([...LIMITS, c.max_items])].sort((a, b) => a - b).map((n) => (
                  <option key={n} value={n}>
                    {n}
                  </option>
                ))}
              </select>
            </div>
            <SwitchRow
              title="Simpan setelah Docky ditutup"
              desc="Kalau mati, riwayat hilang saat Docky ditutup dan hanya yang disematkan yang ditulis ke disk. File-nya tidak dienkripsi."
              checked={c.persist}
              disabled={!c.enabled}
              onChange={(persist) => set({ persist })}
            />
            <div className={`row tall${confirm ? " confirm" : ""}`}>
              <div className="row-text">
                <span className="row-title">{confirm ? "Hapus riwayat?" : "Hapus riwayat"}</span>
                <span className="row-desc">
                  {confirm ? "Tidak bisa dibatalkan. Yang disematkan tetap ada." : `${status?.clips ?? 0} salinan tersimpan, termasuk yang disematkan.`}
                </span>
              </div>
              {confirm ? (
                <div className="inline-actions">
                  <button className="capsule" onClick={() => setConfirm(false)}>
                    Batal
                  </button>
                  <button
                    className="capsule danger"
                    onClick={() => {
                      setConfirm(false);
                      api.clipboardClear();
                    }}
                  >
                    Hapus
                  </button>
                </div>
              ) : (
                <button className="capsule" disabled={!status?.clips} onClick={() => setConfirm(true)}>
                  <Icon name="trash" size={13} />
                  Hapus…
                </button>
              )}
            </div>
          </div>
        </section>

        <section className="section">
          <div className="section-head">App yang tidak dicatat · {c.ignored_apps.length}</div>
          <p className="section-note">
            Kata sandi yang ditandai rahasia oleh app-nya selalu dilewati. Daftar ini untuk app yang tidak memberi tanda.
          </p>
          <ul className="group">
            {c.ignored_apps.map((id) => {
              const app = byId.get(id);
              return (
                <li key={id} className="row app-row" style={{ "--inset": "52px" } as React.CSSProperties}>
                  <AppTile name={app?.name ?? id} installed={app} known={known} size={28} />
                  <span className="grow app-name">
                    <span className="name">{app?.name ?? id}</span>
                    {app && <span className="bundle">{id}</span>}
                    {!app && known && <span className="bundle">Tidak terpasang</span>}
                  </span>
                  <button
                    className="remove"
                    aria-label={`Hapus ${app?.name ?? id} dari daftar`}
                    title="Hapus dari daftar"
                    onClick={() => set({ ignored_apps: c.ignored_apps.filter((x) => x !== id) })}
                  >
                    <Icon name="close" size={14} />
                  </button>
                </li>
              );
            })}
            {c.ignored_apps.length === 0 && <li className="row empty-row muted">Belum ada.</li>}
          </ul>
        </section>

        <div>
          <button
            className={`capsule${adding ? " active-tint" : ""}`}
            onClick={(e) => {
              setAnchor(e.currentTarget);
              setAdding((a) => !a);
            }}
          >
            <Icon name="plus" size={13} />
            Tambah app
          </button>
        </div>
      </div>
      <AddAppPopover
        open={adding}
        anchor={anchor}
        container={container}
        title="Jangan catat salinan dari"
        apps={apps}
        exclude={new Set(c.ignored_apps)}
        onPick={(app: InstalledApp) => set({ ignored_apps: [...c.ignored_apps, app.bundle_id] })}
        onClose={close}
      />
    </>
  );
}
