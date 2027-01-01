import { useEffect, useState } from "react";
import {
  Archive,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Eye,
  Film,
  FolderOpen,
  Image as ImageIcon,
  LayoutGrid,
  List,
  Music,
  RefreshCw,
  Search,
  Trash2,
  X as XIcon,
} from "lucide-react";
import type { Dict } from "../i18n";
import { api, isTauriRuntime, localMediaUrl } from "../lib/api";
import type { ArchiveEntry } from "../types";

interface Props {
  t: Dict;
  onNotify: (msg: string) => void;
}

export function VaultPage({ t, onNotify }: Props) {
  const [entries, setEntries] = useState<ArchiveEntry[]>([]);
  const [platform, setPlatform] = useState<"ALL" | "X" | "TG" | "WEB">("ALL");
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(false);
  const [pruning, setPruning] = useState(false);
  const [previewIdx, setPreviewIdx] = useState<number | null>(null);
  const [brokenThumbs, setBrokenThumbs] = useState<Set<string>>(new Set());
  const [viewMode, setViewMode] = useState<"list" | "grid">(() => {
    const saved = localStorage.getItem("mv_vault_view_mode");
    return saved === "grid" ? "grid" : "list";
  });

  const changeViewMode = (m: "list" | "grid") => {
    setViewMode(m);
    localStorage.setItem("mv_vault_view_mode", m);
  };

  const load = async (targetPlatform = platform, targetQuery = query) => {
    if (!isTauriRuntime()) return;
    setLoading(true);
    try {
      const list = await api.listArchivedMedia(targetPlatform, targetQuery);
      setEntries(list);
      setPreviewIdx(null);
    } catch (e) {
      onNotify(String(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    const timer = setTimeout(() => {
      load(platform, query);
    }, 260);
    return () => clearTimeout(timer);
  }, [platform, query]);

  // Keyboard navigation in Vault Lightbox (Esc, ArrowLeft, ArrowRight)
  useEffect(() => {
    if (previewIdx === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setPreviewIdx(null);
      } else if (e.key === "ArrowLeft") {
        setPreviewIdx((i) => (i !== null && i > 0 ? i - 1 : i));
      } else if (e.key === "ArrowRight") {
        setPreviewIdx((i) => (i !== null && i < entries.length - 1 ? i + 1 : i));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [previewIdx, entries.length]);

  const getFileName = (p: string) => p.split(/[\\/]/).pop() || p;
  const isImageExt = (p: string) => /\.(jpg|jpeg|png|webp|gif)$/i.test(p);
  const isVideoExt = (p: string) => /\.(mp4|webm|mov|m4v)$/i.test(p);
  const isAudioExt = (p: string) => /\.(mp3|m4a|flac|wav|ogg|aac)$/i.test(p);
  const previewItem = previewIdx !== null ? entries[previewIdx] : null;
  const missingCount = entries.filter((e) => !e.exists).length;

  const handlePruneMissing = async () => {
    if (!isTauriRuntime()) return;
    setPruning(true);
    try {
      const removed = await api.pruneMissingArchivedMedia();
      await load();
      onNotify(`${t.vault.pruneMissing}: ${removed}`);
    } catch (e) {
      onNotify(String(e));
    } finally {
      setPruning(false);
    }
  };

  return (
    <div className="p-4 md:p-5 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold flex items-center gap-2">
            <Archive className="w-4 h-4 text-primary" />
            <span>{t.vault.title}</span>
          </h2>
          <p className="text-xs text-muted mt-0.5">{t.vault.subtitle}</p>
        </div>

        <div className="flex flex-wrap items-center gap-2 text-xs">
          <div className="inline-flex rounded-lg bg-card p-0.5 border border-border">
            <button
              onClick={() => changeViewMode("grid")}
              title={t.x.viewGrid}
              className={`p-1.5 rounded-md cursor-pointer transition ${
                viewMode === "grid" ? "bg-primary text-primary-fg" : "text-muted hover:text-fg"
              }`}
            >
              <LayoutGrid className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={() => changeViewMode("list")}
              title={t.x.viewList}
              className={`p-1.5 rounded-md cursor-pointer transition ${
                viewMode === "list" ? "bg-primary text-primary-fg" : "text-muted hover:text-fg"
              }`}
            >
              <List className="w-3.5 h-3.5" />
            </button>
          </div>

          <div className="inline-flex rounded-lg bg-card p-0.5 border border-border">
            {(["ALL", "X", "TG", "WEB"] as const).map((p) => (
              <button
                key={p}
                onClick={() => setPlatform(p)}
                className={`px-2.5 py-1.5 rounded-md cursor-pointer transition ${
                  platform === p ? "bg-primary text-primary-fg font-medium" : "text-muted"
                }`}
              >
                {p === "ALL" ? t.queue.filterAll : p}
              </button>
            ))}
          </div>

          <div className="relative">
            <Search className="w-3.5 h-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && load()}
              placeholder={t.vault.searchPlaceholder}
              className="pl-8 pr-3 py-1.5 rounded-lg bg-card border border-border text-xs focus:outline-none focus:border-primary w-48"
            />
          </div>

          <button
            onClick={handlePruneMissing}
            disabled={pruning}
            className="px-2.5 py-1.5 rounded-lg bg-card border border-border hover:border-error text-muted hover:text-error disabled:opacity-50 cursor-pointer flex items-center gap-1"
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>
              {t.vault.pruneMissing}
              {missingCount > 0 ? ` (${missingCount})` : ""}
            </span>
          </button>

          <button
            onClick={() => load()}
            disabled={loading}
            className="p-1.5 rounded-lg bg-card border border-border hover:border-primary cursor-pointer"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      {entries.length === 0 ? (
        <div className="py-16 rounded-xl border border-dashed border-border bg-card text-center text-xs text-muted">
          {t.vault.empty}
        </div>
      ) : viewMode === "list" ? (
        <div className="space-y-2">
          {entries.map((item, idx) => {
            const canPreviewImg = item.exists && isImageExt(item.localPath) && !brokenThumbs.has(item.archiveKey);
            const canPreview =
              item.exists &&
              (isImageExt(item.localPath) || isVideoExt(item.localPath) || isAudioExt(item.localPath));
            return (
              <div
                key={item.archiveKey}
                className="bg-card border border-border rounded-xl p-2.5 flex flex-wrap items-center justify-between gap-3 text-xs"
              >
                <div className="flex items-center gap-3 min-w-0 flex-1">
                  <div
                    onClick={() => canPreview && setPreviewIdx(idx)}
                    className={`w-12 h-9 rounded-md bg-bg border border-border overflow-hidden flex items-center justify-center shrink-0 ${
                      canPreview ? "cursor-pointer hover:border-primary" : ""
                    }`}
                  >
                    {canPreviewImg ? (
                      <img
                        src={localMediaUrl(item.localPath)}
                        alt={getFileName(item.localPath)}
                        loading="lazy"
                        onError={() => setBrokenThumbs((s) => new Set(s).add(item.archiveKey))}
                        className="w-full h-full object-cover"
                      />
                    ) : isImageExt(item.localPath) ? (
                      <ImageIcon className="w-4 h-4 text-muted" />
                    ) : isAudioExt(item.localPath) ? (
                      <Music className="w-4 h-4 text-primary" />
                    ) : (
                      <Film className="w-4 h-4 text-muted" />
                    )}
                  </div>
                  <span className="px-1.5 py-0.5 rounded bg-secondary font-bold shrink-0">
                    {item.platform}
                  </span>
                  <div className="min-w-0">
                    <div className="font-medium truncate flex items-center gap-2">
                      <span className="truncate">{getFileName(item.localPath)}</span>
                      {!item.exists && (
                        <span className="px-1.5 py-0.5 rounded bg-error/15 text-error text-[10px] shrink-0">
                          {t.vault.missingFile}
                        </span>
                      )}
                    </div>
                    <div className="text-[11px] text-muted truncate font-mono mt-0.5">
                      {item.sourceId} · {item.archivedAt.slice(0, 16).replace("T", " ")}
                    </div>
                  </div>
                </div>

                <div className="flex items-center gap-1.5 shrink-0">
                  {canPreview && (
                    <button
                      onClick={() => setPreviewIdx(idx)}
                      className="p-1.5 rounded bg-secondary border border-border hover:border-primary cursor-pointer"
                      title="Preview"
                    >
                      <Eye className="w-3.5 h-3.5" />
                    </button>
                  )}
                  {item.exists && (
                    <>
                      <button
                        onClick={() => api.openLocalFile(item.localPath).catch((e) => onNotify(String(e)))}
                        className="px-2.5 py-1 rounded bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1"
                      >
                        <ExternalLink className="w-3 h-3" />
                        <span>{t.vault.openFile}</span>
                      </button>
                      <button
                        onClick={() => api.revealLocalFile(item.localPath).catch((e) => onNotify(String(e)))}
                        className="px-2.5 py-1 rounded bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1"
                      >
                        <FolderOpen className="w-3 h-3" />
                        <span>{t.queue.openFolder}</span>
                      </button>
                    </>
                  )}
                  <button
                    onClick={async () => {
                      await api.deleteArchivedEntry(item.archiveKey, false);
                      load();
                    }}
                    title={t.vault.removeRecord}
                    className="p-1.5 rounded bg-secondary border border-border hover:border-error text-muted hover:text-error cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-3">
          {entries.map((item, idx) => {
            const canPreviewImg = item.exists && isImageExt(item.localPath) && !brokenThumbs.has(item.archiveKey);
            const canPreview =
              item.exists &&
              (isImageExt(item.localPath) || isVideoExt(item.localPath) || isAudioExt(item.localPath));
            return (
              <div
                key={item.archiveKey}
                className="bg-card border border-border rounded-xl overflow-hidden flex flex-col text-xs"
              >
                <div
                  onClick={() => canPreview && setPreviewIdx(idx)}
                  className={`relative aspect-video bg-bg flex items-center justify-center overflow-hidden ${
                    canPreview ? "cursor-pointer group" : ""
                  }`}
                >
                  <span className="px-1.5 py-0.5 rounded bg-card/90 border border-border font-bold absolute top-2 left-2 text-[10px] z-10">
                    {item.platform}
                  </span>
                  {!item.exists && (
                    <span className="px-1.5 py-0.5 rounded bg-error/20 text-error absolute top-2 right-2 text-[10px] z-10">
                      {t.vault.missingFile}
                    </span>
                  )}
                  {canPreviewImg ? (
                    <img
                      src={localMediaUrl(item.localPath)}
                      alt={getFileName(item.localPath)}
                      loading="lazy"
                      onError={() => setBrokenThumbs((s) => new Set(s).add(item.archiveKey))}
                      className="w-full h-full object-cover group-hover:scale-[1.02] transition"
                    />
                  ) : isImageExt(item.localPath) ? (
                    <ImageIcon className="w-8 h-8 text-muted" />
                  ) : isAudioExt(item.localPath) ? (
                    <div className="flex flex-col items-center gap-1 text-primary">
                      <Music className="w-8 h-8" />
                      {canPreview && <span className="text-[10px]">Audio</span>}
                    </div>
                  ) : (
                    <div className="flex flex-col items-center gap-1 text-muted">
                      <Film className="w-8 h-8" />
                      {canPreview && <span className="text-[10px]">Play</span>}
                    </div>
                  )}
                </div>
                <div className="p-3 space-y-2 flex-1 flex flex-col justify-between">
                  <div>
                    <div className="font-medium truncate">{getFileName(item.localPath)}</div>
                    <div className="text-[11px] text-muted font-mono truncate mt-0.5">
                      {item.sourceId} · {item.archivedAt.slice(0, 10)}
                    </div>
                  </div>
                  <div className="flex items-center justify-between gap-1.5 pt-1 border-t border-border">
                    <div className="flex items-center gap-1">
                      {canPreview && (
                        <button
                          onClick={() => setPreviewIdx(idx)}
                          className="p-1 rounded bg-secondary border border-border hover:border-primary cursor-pointer"
                          title="Preview"
                        >
                          <Eye className="w-3.5 h-3.5" />
                        </button>
                      )}
                      {item.exists && (
                        <>
                          <button
                            onClick={() => api.openLocalFile(item.localPath).catch((e) => onNotify(String(e)))}
                            className="px-2 py-1 rounded bg-secondary border border-border hover:border-primary cursor-pointer"
                          >
                            {t.vault.openFile}
                          </button>
                          <button
                            onClick={() => api.revealLocalFile(item.localPath).catch((e) => onNotify(String(e)))}
                            className="p-1 rounded bg-secondary border border-border hover:border-primary cursor-pointer"
                            title={t.queue.openFolder}
                          >
                            <FolderOpen className="w-3.5 h-3.5" />
                          </button>
                        </>
                      )}
                    </div>
                    <button
                      onClick={async () => {
                        await api.deleteArchivedEntry(item.archiveKey, false);
                        load();
                      }}
                      title={t.vault.removeRecord}
                      className="p-1 rounded bg-secondary border border-border hover:border-error text-muted hover:text-error cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* Vault Local Media Lightbox (Images + Range-streamed Video + Audio) */}
      {previewItem && previewIdx !== null && (
        <div
          onClick={() => setPreviewIdx(null)}
          className="fixed inset-0 z-50 bg-black/80 backdrop-blur-xs flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="bg-card border border-border rounded-2xl max-w-4xl w-full overflow-hidden shadow-2xl flex flex-col max-h-[90vh]"
          >
            <div className="px-4 py-3 border-b border-border flex items-center justify-between gap-3 text-xs">
              <div className="flex items-center gap-2 min-w-0">
                <span className="px-1.5 py-0.5 rounded bg-secondary font-bold">{previewItem.platform}</span>
                <span className="font-medium truncate">{getFileName(previewItem.localPath)}</span>
                <span className="text-muted font-mono shrink-0">
                  {previewIdx + 1} / {entries.length}
                </span>
              </div>
              <button
                onClick={() => setPreviewIdx(null)}
                className="p-1 rounded hover:bg-secondary text-muted hover:text-fg cursor-pointer"
              >
                <XIcon className="w-4 h-4" />
              </button>
            </div>

            <div className="relative bg-black flex items-center justify-center min-h-[300px] max-h-[68vh] overflow-hidden">
              {previewIdx > 0 && (
                <button
                  onClick={() => setPreviewIdx((i) => (i !== null && i > 0 ? i - 1 : i))}
                  className="absolute left-3 z-10 p-2 rounded-full bg-card/80 border border-border hover:border-primary cursor-pointer"
                >
                  <ChevronLeft className="w-4 h-4" />
                </button>
              )}
              {isImageExt(previewItem.localPath) ? (
                <img
                  src={localMediaUrl(previewItem.localPath)}
                  alt={getFileName(previewItem.localPath)}
                  className="max-h-[66vh] max-w-full object-contain"
                />
              ) : isVideoExt(previewItem.localPath) ? (
                <video
                  key={previewItem.archiveKey}
                  src={localMediaUrl(previewItem.localPath)}
                  controls
                  autoPlay
                  className="max-h-[66vh] max-w-full"
                />
              ) : isAudioExt(previewItem.localPath) ? (
                <div className="flex flex-col items-center gap-4 p-8 w-full max-w-md">
                  <div className="w-16 h-16 rounded-2xl bg-primary/15 border border-primary/40 flex items-center justify-center text-primary">
                    <Music className="w-8 h-8" />
                  </div>
                  <div className="text-xs text-white/90 font-medium text-center break-all">
                    {getFileName(previewItem.localPath)}
                  </div>
                  <audio
                    key={previewItem.archiveKey}
                    src={localMediaUrl(previewItem.localPath)}
                    controls
                    autoPlay
                    className="w-full"
                  />
                </div>
              ) : (
                <Film className="w-12 h-12 text-muted" />
              )}
              {previewIdx < entries.length - 1 && (
                <button
                  onClick={() => setPreviewIdx((i) => (i !== null && i < entries.length - 1 ? i + 1 : i))}
                  className="absolute right-3 z-10 p-2 rounded-full bg-card/80 border border-border hover:border-primary cursor-pointer"
                >
                  <ChevronRight className="w-4 h-4" />
                </button>
              )}
            </div>

            <div className="px-4 py-3 border-t border-border flex items-center justify-between gap-2 text-xs">
              <span className="text-muted font-mono truncate">{previewItem.localPath}</span>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  onClick={() => api.openLocalFile(previewItem.localPath).catch((e) => onNotify(String(e)))}
                  className="px-3 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  <span>{t.vault.openFile}</span>
                </button>
                <button
                  onClick={() => api.revealLocalFile(previewItem.localPath).catch((e) => onNotify(String(e)))}
                  className="px-3 py-1.5 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 cursor-pointer flex items-center gap-1"
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  <span>{t.queue.openFolder}</span>
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
