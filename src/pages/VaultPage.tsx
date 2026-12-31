import { useEffect, useState } from "react";
import {
  Archive,
  ExternalLink,
  Film,
  FolderOpen,
  Image as ImageIcon,
  LayoutGrid,
  List,
  RefreshCw,
  Search,
  Trash2,
} from "lucide-react";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import type { Dict } from "../i18n";
import { api, isTauriRuntime } from "../lib/api";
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
  const [viewMode, setViewMode] = useState<"list" | "grid">(() => {
    const saved = localStorage.getItem("mv_vault_view_mode");
    return saved === "grid" ? "grid" : "list";
  });

  const changeViewMode = (m: "list" | "grid") => {
    setViewMode(m);
    localStorage.setItem("mv_vault_view_mode", m);
  };

  const load = async () => {
    if (!isTauriRuntime()) return;
    setLoading(true);
    try {
      const list = await api.listArchivedMedia(platform, query);
      setEntries(list);
    } catch (e) {
      onNotify(String(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, [platform]);

  const getFileName = (p: string) => p.split(/[\\/]/).pop() || p;
  const isImageExt = (p: string) => /\.(jpg|jpeg|png|webp|gif)$/i.test(p);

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
            onClick={load}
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
          {entries.map((item) => (
            <div
              key={item.archiveKey}
              className="bg-card border border-border rounded-xl p-3 flex flex-wrap items-center justify-between gap-3 text-xs"
            >
              <div className="flex items-center gap-3 min-w-0 flex-1">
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
                {item.exists && (
                  <>
                    <button
                      onClick={() => openPath(item.localPath).catch((e) => onNotify(String(e)))}
                      className="px-2.5 py-1 rounded bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1"
                    >
                      <ExternalLink className="w-3 h-3" />
                      <span>{t.vault.openFile}</span>
                    </button>
                    <button
                      onClick={() => revealItemInDir(item.localPath).catch((e) => onNotify(String(e)))}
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
          ))}
        </div>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-3">
          {entries.map((item) => (
            <div
              key={item.archiveKey}
              className="bg-card border border-border rounded-xl overflow-hidden flex flex-col text-xs"
            >
              <div className="relative aspect-video bg-bg flex items-center justify-center">
                <span className="px-1.5 py-0.5 rounded bg-card/90 border border-border font-bold absolute top-2 left-2 text-[10px]">
                  {item.platform}
                </span>
                {!item.exists && (
                  <span className="px-1.5 py-0.5 rounded bg-error/20 text-error absolute top-2 right-2 text-[10px]">
                    {t.vault.missingFile}
                  </span>
                )}
                {isImageExt(item.localPath) ? (
                  <ImageIcon className="w-8 h-8 text-muted" />
                ) : (
                  <Film className="w-8 h-8 text-muted" />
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
                    {item.exists && (
                      <>
                        <button
                          onClick={() => openPath(item.localPath).catch((e) => onNotify(String(e)))}
                          className="px-2 py-1 rounded bg-secondary border border-border hover:border-primary cursor-pointer"
                        >
                          {t.vault.openFile}
                        </button>
                        <button
                          onClick={() => revealItemInDir(item.localPath).catch((e) => onNotify(String(e)))}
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
          ))}
        </div>
      )}
    </div>
  );
}
