import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorMessage, on, type ClipView } from "../api";
import { Icon } from "../components/Icon";
import "./clipboard.css";

/** "baru saja", "6 menit lalu", "3 jam lalu", "2 hari lalu". */
function ago(seconds: number, now = Date.now() / 1000): string {
  const m = Math.floor((now - seconds) / 60);
  if (m < 1) return "baru saja";
  if (m < 60) return `${m} menit lalu`;
  if (m < 60 * 24) return `${Math.floor(m / 60)} jam lalu`;
  return `${Math.floor(m / (60 * 24))} hari lalu`;
}

const HEX = /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i;

/** Gambar kecil per salinan. Isinya tidak pernah berubah, jadi cukup diminta sekali. */
const thumbnails = new Map<number, Promise<string | null>>();

function Thumbnail({ id, size: [width, height] }: { id: number; size: [number, number] }) {
  const [src, setSrc] = useState<string | null>(null);
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    let cancelled = false;
    // Hanya yang terlihat atau hampir terlihat, karena membuka gambar besar itu berat.
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return;
        observer.disconnect();
        let wanted = thumbnails.get(id);
        if (!wanted) {
          wanted = api.clipboardThumbnail(id).catch(() => null);
          thumbnails.set(id, wanted);
          // Yang gagal boleh dicoba lagi saat riwayat dibuka berikutnya.
          wanted.then((s) => s === null && thumbnails.delete(id));
        }
        wanted.then((s) => !cancelled && setSrc(s));
      },
      { root: ref.current?.closest(".clip-list"), rootMargin: "200px" },
    );
    if (ref.current) observer.observe(ref.current);
    return () => {
      cancelled = true;
      observer.disconnect();
    };
  }, [id]);
  // Ukuran dipesan dari awal supaya daftar tidak bergeser saat gambarnya datang.
  const scale = Math.min(320 / width, 84 / height, 1);
  const style = { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
  return <span className="clip-image" ref={ref} style={style}>{src && <img src={src} alt="" />}</span>;
}

/** Jendela riwayat clipboard: cari, pilih dengan panah, lalu Return atau klik untuk menempel. */
export function ClipboardWindow() {
  const [query, setQuery] = useState("");
  /** Hasil pencarian beserta kata kuncinya, karena bisa tertinggal dari yang sedang diketik. */
  const [found, setFound] = useState<{ query: string; clips: ClipView[] } | null>(null);
  const [hi, setHi] = useState(0);
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [canPaste, setCanPaste] = useState(true);
  /** Satu salinan per pembukaan: klik dua kali atau Return berulang tidak menempel dua kali. */
  const using = useRef(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const queryRef = useRef("");
  const pointer = useRef<{ x: number; y: number } | null>(null);
  queryRef.current = query;

  const load = useCallback(async (q: string) => {
    const clips = await api.clipboardSearch(q);
    if (!q) {
      // Daftar lengkap: lupakan gambar kecil dari salinan yang sudah tidak ada.
      const ids = new Set(clips.map((c) => c.id));
      for (const id of thumbnails.keys()) if (!ids.has(id)) thumbnails.delete(id);
    }
    // Jawaban untuk ketikan sebelumnya diabaikan.
    if (queryRef.current === q) setFound({ query: q, clips });
    return clips;
  }, []);

  // Dibuka: kosongkan pencarian, muat isi terbaru, baru minta jendela ditampilkan.
  const opened = useCallback(async () => {
    setQuery("");
    queryRef.current = "";
    setHi(0);
    setConfirm(false);
    setError(null);
    pointer.current = null;
    using.current = false;
    await Promise.all([
      load("").catch((e) => setError(errorMessage(e))),
      api.clipboardCanPaste().then(setCanPaste).catch(() => setCanPaste(false)),
    ]);
    if (listRef.current) listRef.current.scrollTop = 0;
    await api.clipboardReady().catch(() => {});
    inputRef.current?.focus();
  }, [load]);

  useEffect(() => {
    opened();
    return on("clipboard-open", opened);
  }, [opened]);

  useEffect(() => on("clipboard-changed", () => load(queryRef.current).catch(() => {})), [load]);

  useEffect(() => {
    listRef.current?.querySelector(".hl")?.scrollIntoView({ block: "nearest" });
  }, [hi]);

  const list = found?.clips ?? [];
  const at = Math.min(Math.max(0, hi), list.length - 1);

  const search = (q: string) => {
    setQuery(q);
    queryRef.current = q;
    setHi(0);
    load(q).catch((e) => setError(errorMessage(e)));
  };

  const use = (clip: ClipView) => {
    if (using.current) return;
    using.current = true;
    setError(null);
    api.clipboardUse(clip.id).catch((e) => {
      using.current = false;
      setError(errorMessage(e));
    });
  };

  /** Return tepat setelah mengetik: tunggu hasil untuk kata yang sekarang, jangan pakai daftar lama. */
  const useHighlighted = async () => {
    if (found?.query === query) {
      if (list[at]) use(list[at]);
      return;
    }
    try {
      const [first] = await load(query);
      if (first && queryRef.current === query) use(first);
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  /** Sorotan ikut kursor hanya kalau kursornya bergerak, bukan karena daftar bergeser di bawahnya. */
  const onPointer = (e: React.MouseEvent, i: number) => {
    const last = pointer.current;
    pointer.current = { x: e.screenX, y: e.screenY };
    if (last && (last.x !== e.screenX || last.y !== e.screenY)) setHi(i);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      api.hideClipboard();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setHi(Math.min(list.length - 1, at + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setHi(Math.max(0, at - 1));
    } else if (e.key === "Enter" && e.target === inputRef.current && !e.nativeEvent.isComposing) {
      e.preventDefault();
      useHighlighted();
    }
  };

  return (
    <div className="clip-window" onKeyDown={onKeyDown}>
      <div className="search-field clip-search">
        <Icon name="search" size={14} />
        <input
          ref={inputRef}
          value={query}
          placeholder="Cari di riwayat clipboard"
          aria-label="Cari di riwayat clipboard"
          spellCheck={false}
          onChange={(e) => search(e.target.value)}
        />
      </div>

      <ul className="clip-list" ref={listRef}>
        {list.map((c, i) => (
          <li key={c.id} className={i === at ? "hl" : ""} onMouseMove={(e) => onPointer(e, i)}>
            <button className="clip-main" onClick={() => use(c)}>
              {c.image ? (
                <Thumbnail id={c.id} size={c.image} />
              ) : (
                <span className="clip-text">
                  {HEX.test(c.preview.trim()) && <i className="clip-color" style={{ background: c.preview.trim() }} />}
                  {c.preview}
                </span>
              )}
              <span className="clip-meta">
                {[c.image && `Gambar ${c.image[0]} × ${c.image[1]}`, c.source, ago(c.copied_at), c.chars > 300 ? `${c.chars.toLocaleString("id-ID")} karakter` : null]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </button>
            <button
              className={`clip-action${c.pinned ? " on" : ""}`}
              aria-pressed={c.pinned}
              aria-label={c.pinned ? "Lepas sematan" : "Sematkan"}
              title={c.pinned ? "Lepas sematan" : "Sematkan"}
              onClick={() => api.clipboardTogglePin(c.id)}
            >
              <Icon name="pin" size={14} />
            </button>
            <button className="clip-action" aria-label="Hapus dari riwayat" title="Hapus dari riwayat" onClick={() => api.clipboardRemove(c.id)}>
              <Icon name="close" size={14} />
            </button>
          </li>
        ))}
        {found && list.length === 0 && (
          <li className="clip-empty">
            {found.query.trim() ? "Tidak ada yang cocok." : "Belum ada riwayat. Teks dan gambar yang kamu salin mulai sekarang muncul di sini."}
          </li>
        )}
      </ul>

      <div className="clip-foot">
        {error ? (
          <span className="error">{error}</span>
        ) : confirm ? (
          <>
            <span>Hapus semua yang tidak disematkan?</span>
            <span className="spacer" />
            <button className="capsule small" onClick={() => setConfirm(false)}>
              Batal
            </button>
            <button
              className="capsule small danger"
              onClick={() => {
                setConfirm(false);
                api.clipboardClear();
                inputRef.current?.focus();
              }}
            >
              Hapus
            </button>
          </>
        ) : (
          <>
            <span className="subtle">{canPaste ? "Return untuk menempel" : "Return untuk salin, lalu ⌘V"}</span>
            {!canPaste && (
              <button className="capsule small plain" onClick={() => api.openSettings("clipboard")}>
                Izinkan tempel…
              </button>
            )}
            <span className="spacer" />
            <button className="capsule small plain" disabled={!list.some((c) => !c.pinned)} onClick={() => setConfirm(true)}>
              Hapus riwayat…
            </button>
          </>
        )}
      </div>
    </div>
  );
}
