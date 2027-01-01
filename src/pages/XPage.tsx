import { useEffect, useMemo, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  Eye,
  Film,
  Image as ImageIcon,
  LayoutGrid,
  List,
  Plus,
  Search,
  Sparkles,
  Square,
  Trash2,
  X as XIcon,
} from "lucide-react";
import type { Dict } from "../i18n";
import { api, formatDuration, isTauriRuntime, proxyMediaUrl, proxyThumbUrl } from "../lib/api";
import type { AppSettings, EnqueueTaskRequest, XCreatorHistory, XMediaItem } from "../types";

interface Props {
  t: Dict;
  settings: AppSettings;
  prefillUrl?: string;
  onConsumePrefill?: () => void;
  onRefreshBootstrap?: () => Promise<void>;
  onNotify: (msg: string) => void;
  onNavigateQueue: () => void;
}

export function XPage({
  t,
  settings,
  prefillUrl,
  onConsumePrefill,
  onRefreshBootstrap,
  onNotify,
  onNavigateQueue,
}: Props) {
  const [creators, setCreators] = useState<XCreatorHistory[]>([]);
  const [mediaItems, setMediaItems] = useState<XMediaItem[]>([]);
  const [activeCreator, setActiveCreator] = useState<string>("ALL");
  const [historyQuery, setHistoryQuery] = useState("");
  const [viewMode, setViewMode] = useState<"grid" | "list">(() => {
    const saved = localStorage.getItem("mv_x_view_mode");
    return saved === "list" ? "list" : "grid";
  });

  const [inputVal, setInputVal] = useState("");
  const [dateStart, setDateStart] = useState("");
  const [dateEnd, setDateEnd] = useState("");
  const [mediaType, setMediaType] = useState<"all" | "image" | "video" | "gif">("all");
  const [includeRetweets, setIncludeRetweets] = useState(false);
  const [includeQuotes, setIncludeQuotes] = useState(false);
  const [maxItems, setMaxItems] = useState<number>(180);
  const [deepSearch, setDeepSearch] = useState(false);
  const [skipArchived, setSkipArchived] = useState(settings.skipArchived);

  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [failedThumbs, setFailedThumbs] = useState<Set<string>>(new Set());
  const [failedAvatars, setFailedAvatars] = useState<Set<string>>(new Set());
  const [previewItem, setPreviewItem] = useState<XMediaItem | null>(null);
  const [lightboxFallback, setLightboxFallback] = useState(false);
  const [videoPreviewErr, setVideoPreviewErr] = useState(false);
  const [confirmClearHistory, setConfirmClearHistory] = useState(false);
  const [confirmClearList, setConfirmClearList] = useState(false);
  const [showBatch, setShowBatch] = useState(false);
  const [batchText, setBatchText] = useState("");
  const [batchProgress, setBatchProgress] = useState<string>("");
  const [loading, setLoading] = useState(false);
  const [visibleCount, setVisibleCount] = useState(60);
  const lastClickedIdxRef = useRef<number | null>(null);

  const changeViewMode = (mode: "grid" | "list") => {
    setViewMode(mode);
    localStorage.setItem("mv_x_view_mode", mode);
  };

  const refreshHistoryAndCache = async (targetCreator?: string) => {
    if (!isTauriRuntime()) return;
    try {
      const [hList, mList] = await Promise.all([
        api.listXCreators(),
        api.listXMediaCache(targetCreator === "ALL" ? undefined : targetCreator),
      ]);
      setCreators(hList);
      setMediaItems(mList);
    } catch (e) {
      onNotify(String(e));
    }
  };

  useEffect(() => {
    refreshHistoryAndCache(activeCreator);
  }, [activeCreator]);

  useEffect(() => {
    if (prefillUrl) {
      setInputVal(prefillUrl);
      onConsumePrefill?.();
    }
  }, [prefillUrl, onConsumePrefill]);

  // Auto-reset two-step confirm buttons after 3 seconds
  useEffect(() => {
    if (!confirmClearHistory) return;
    const id = setTimeout(() => setConfirmClearHistory(false), 3000);
    return () => clearTimeout(id);
  }, [confirmClearHistory]);

  useEffect(() => {
    if (!confirmClearList) return;
    const id = setTimeout(() => setConfirmClearList(false), 3000);
    return () => clearTimeout(id);
  }, [confirmClearList]);

  const filteredCreators = useMemo(() => {
    const q = historyQuery.trim().toLowerCase();
    if (!q) return creators;
    return creators.filter(
      (c) => c.handle.toLowerCase().includes(q) || c.displayName.toLowerCase().includes(q)
    );
  }, [creators, historyQuery]);

  const activeScopeMedia = useMemo(() => {
    return mediaItems.filter((item) => {
      if (activeCreator !== "ALL" && item.creatorHandle.toLowerCase() !== activeCreator.toLowerCase()) {
        return false;
      }
      return true;
    });
  }, [mediaItems, activeCreator]);

  const mediaTypeCounts = useMemo(() => {
    let video = 0;
    let image = 0;
    let gif = 0;
    for (const m of activeScopeMedia) {
      if (m.mediaType === "video") video += 1;
      else if (m.mediaType === "gif") gif += 1;
      else image += 1;
    }
    return { video, image, gif };
  }, [activeScopeMedia]);

  const filteredMedia = useMemo(() => {
    return activeScopeMedia.filter((item) => {
      if (mediaType !== "all" && item.mediaType !== mediaType) return false;
      if (dateStart && item.date && item.date < dateStart) return false;
      if (dateEnd && item.date && item.date > dateEnd) return false;
      if (skipArchived && item.archived) return false;
      return true;
    });
  }, [activeScopeMedia, mediaType, dateStart, dateEnd, skipArchived]);

  const visibleMedia = useMemo(
    () => filteredMedia.slice(0, visibleCount),
    [filteredMedia, visibleCount]
  );

  useEffect(() => {
    setVisibleCount(60);
  }, [activeCreator, mediaType, dateStart, dateEnd, skipArchived]);

  // Keyboard navigation in Lightbox (Esc, ArrowLeft, ArrowRight)
  useEffect(() => {
    setLightboxFallback(false);
    setVideoPreviewErr(false);
    if (!previewItem) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setPreviewItem(null);
      } else if (e.key === "ArrowLeft") {
        const idx = filteredMedia.findIndex((m) => m.id === previewItem.id);
        if (idx > 0) setPreviewItem(filteredMedia[idx - 1]);
      } else if (e.key === "ArrowRight") {
        const idx = filteredMedia.findIndex((m) => m.id === previewItem.id);
        if (idx >= 0 && idx < filteredMedia.length - 1) setPreviewItem(filteredMedia[idx + 1]);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [previewItem, filteredMedia]);

  const handleFetch = async () => {
    const trimmedInput = inputVal.trim();
    if (!trimmedInput) return;
    const isSingleTweet = /\/status(?:es)?\/\d+/i.test(trimmedInput);
    setLoading(true);
    setFailedThumbs(new Set());
    setFailedAvatars(new Set());
    try {
      const res = await api.fetchXMedia({
        input: trimmedInput,
        dateStart: dateStart || undefined,
        dateEnd: dateEnd || undefined,
        includeRetweets,
        includeQuotes,
        deepSearchMode: deepSearch,
        maxItems,
      });
      onRefreshBootstrap?.().catch(() => {});
      setActiveCreator(res.handle);
      if (isSingleTweet && res.items.length > 0) {
        setMediaType("all");
        setDateStart("");
        setDateEnd("");
        if (res.items.every((item) => item.archived)) {
          setSkipArchived(false);
        }
        setSelectedIds(new Set(res.items.map((item) => item.id)));
      }
      await refreshHistoryAndCache(res.handle);
      if (res.warning) {
        onNotify(res.warning);
      } else {
        onNotify(`@${res.handle}: ${res.items.length} ${t.x.selectedUnit}`);
      }
    } catch (e) {
      onNotify(String(e));
    } finally {
      setLoading(false);
    }
  };

  const handleSelectCreator = (handle: string) => {
    setActiveCreator(handle);
    if (handle !== "ALL") setInputVal(handle);
    setSelectedIds(new Set());
    lastClickedIdxRef.current = null;
  };

  const handleRemoveCreator = async (handle: string) => {
    try {
      await api.removeXCreator(handle);
      if (activeCreator.toLowerCase() === handle.toLowerCase()) {
        setActiveCreator("ALL");
      }
      setSelectedIds(new Set());
      await refreshHistoryAndCache("ALL");
      onNotify(`@${handle} removed`);
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleClearAllHistory = async () => {
    if (!confirmClearHistory) {
      setConfirmClearHistory(true);
      return;
    }
    setConfirmClearHistory(false);
    try {
      await api.clearAllXCreators();
      setCreators([]);
      setMediaItems([]);
      setSelectedIds(new Set());
      setActiveCreator("ALL");
      onNotify(t.x.clearHistory);
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleClearCurrentList = async () => {
    if (!confirmClearList) {
      setConfirmClearList(true);
      return;
    }
    setConfirmClearList(false);
    try {
      await api.clearXMediaCache(activeCreator === "ALL" ? undefined : activeCreator);
      setSelectedIds(new Set());
      await refreshHistoryAndCache(activeCreator);
      onNotify(t.x.clearList);
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleSubscribe = async () => {
    const handle = activeCreator !== "ALL" ? activeCreator : inputVal.trim().replace(/^@/, "");
    if (!handle) return;
    try {
      await api.addSubscription("X", handle, `@${handle}`);
      await refreshHistoryAndCache(activeCreator);
      onNotify(`+ @${handle}`);
    } catch (e) {
      onNotify(String(e));
    }
  };

  const setDatePreset = (preset: "30d" | "year" | "all") => {
    const now = new Date();
    const fmt = (d: Date) => d.toISOString().slice(0, 10);
    if (preset === "all") {
      setDateStart("");
      setDateEnd("");
      return;
    }
    setDateEnd(fmt(now));
    if (preset === "30d") {
      const prev = new Date(now.getTime() - 30 * 86400 * 1000);
      setDateStart(fmt(prev));
    } else {
      setDateStart(`${now.getFullYear()}-01-01`);
    }
  };

  // Supports Shift+Click range selection across the grid
  const handleCardClick = (item: XMediaItem, idx: number, shiftKey: boolean) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (shiftKey && lastClickedIdxRef.current !== null) {
        const start = Math.min(lastClickedIdxRef.current, idx);
        const end = Math.max(lastClickedIdxRef.current, idx);
        for (let i = start; i <= end; i++) {
          if (filteredMedia[i]) next.add(filteredMedia[i].id);
        }
      } else {
        if (next.has(item.id)) next.delete(item.id);
        else next.add(item.id);
      }
      return next;
    });
    lastClickedIdxRef.current = idx;
  };

  const extractExt = (item: XMediaItem): string => {
    try {
      if (item.metadataJson) {
        const meta = JSON.parse(item.metadataJson);
        if (typeof meta?.extension === "string" && meta.extension.trim()) {
          return meta.extension.trim().toLowerCase().replace(/^\./, "");
        }
      }
    } catch {
      // ignore invalid json
    }
    const cleanUrl = item.mediaUrl.split("?")[0];
    const m = cleanUrl.match(/\.([a-zA-Z0-9]{2,5})$/);
    if (m) {
      const ext = m[1].toLowerCase();
      if (ext === "m3u8") return "mp4";
      return ext;
    }
    return item.mediaType === "image" ? "jpg" : "mp4";
  };

  const extractPlaylistItem = (item: XMediaItem): number | undefined => {
    try {
      if (item.metadataJson) {
        const meta = JSON.parse(item.metadataJson);
        const n = Number(meta?.playlist_item);
        if (Number.isInteger(n) && n > 0) return n;
      }
    } catch {
      // ignore invalid json
    }
    return undefined;
  };

  const enqueueItems = async (itemsToQueue: XMediaItem[]) => {
    if (!itemsToQueue.length) return;
    const reqs: EnqueueTaskRequest[] = itemsToQueue.map((item) => {
      const isYtdlOrHls =
        item.mediaUrl.startsWith("ytdl:") || item.mediaUrl.toLowerCase().includes(".m3u8");
      const normalizedUrl = item.mediaUrl.startsWith("ytdl:")
        ? item.mediaUrl.slice(5)
        : item.mediaUrl;
      const ext = extractExt(item);
      const playlistItem = extractPlaylistItem(item);
      return {
        platform: "X",
        engine: isYtdlOrHls
          ? "yt-dlp + FFmpeg"
          : item.mediaType === "image"
          ? `gallery-dl · ${ext.toUpperCase()}`
          : "direct · MP4",
        title: item.title || `@${item.creatorHandle} #${item.tweetId}`,
        author: item.creatorHandle,
        sourceUrl: normalizedUrl,
        archiveKey: `X:${item.id}`,
        mediaId: item.id,
        ext,
        isLivestream: false,
        payload: isYtdlOrHls
          ? {
              mode: "merge",
              useCookies: true,
              embedMetadata: false,
              ...(playlistItem ? { playlistItem } : {}),
              tweetUrl: `https://x.com/${item.creatorHandle}/status/${item.tweetId}`,
              caption: item.title,
              publishDate: item.date,
            }
          : {
              directMedia: true,
              isGif: item.mediaType === "gif",
              ...(playlistItem ? { playlistItem } : {}),
              tweetUrl: `https://x.com/${item.creatorHandle}/status/${item.tweetId}`,
              caption: item.title,
              publishDate: item.date,
            },
      };
    });
    try {
      const created = await api.enqueueDownloads(reqs);
      onNotify(`+${created.length}`);
      onNavigateQueue();
    } catch (e) {
      onNotify(String(e));
    }
  };

  const selectedItems = filteredMedia.filter((m) => selectedIds.has(m.id));
  const totalCreatorsMediaCount = useMemo(
    () => creators.reduce((sum, c) => sum + (c.mediaCount || 0), 0),
    [creators]
  );

  return (
    <div className="flex flex-col lg:flex-row gap-4 p-4 md:p-5 pb-24 min-h-0 flex-1">
      {/* Left Column: History Creators Panel */}
      <aside className="lg:w-64 xl:w-72 shrink-0 bg-card border border-border rounded-xl p-3 flex flex-col gap-2.5 self-start lg:sticky lg:top-4">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <h3 className="text-xs font-semibold">{t.x.historyTitle}</h3>
            <span className="px-1.5 py-0.5 rounded-full text-xs font-mono bg-secondary text-muted">
              {creators.length}
            </span>
          </div>
          <button
            onClick={handleClearAllHistory}
            className={`text-xs transition cursor-pointer flex items-center gap-1 px-1.5 py-0.5 rounded ${
              confirmClearHistory
                ? "bg-error text-white font-semibold"
                : "text-muted hover:text-error"
            }`}
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>{confirmClearHistory ? t.x.confirmClearHistory : t.x.clearHistory}</span>
          </button>
        </div>

        <input
          value={historyQuery}
          onChange={(e) => setHistoryQuery(e.target.value)}
          placeholder={t.x.searchHistory}
          className="w-full px-2.5 py-1.5 rounded-lg bg-bg border border-border text-xs focus:outline-none focus:border-primary"
        />

        <button
          onClick={() => handleSelectCreator("ALL")}
          className={`w-full text-left px-2.5 py-2 rounded-lg border text-xs flex items-center justify-between transition cursor-pointer ${
            activeCreator === "ALL"
              ? "border-primary bg-primary/10 text-primary font-semibold"
              : "border-border bg-bg hover:border-primary"
          }`}
        >
          <span>{t.x.allCreators}</span>
          <span className="font-mono text-muted">{totalCreatorsMediaCount}</span>
        </button>

        <div className="space-y-1.5 max-h-[420px] overflow-y-auto pr-0.5">
          {filteredCreators.length === 0 ? (
            <div className="py-6 text-center text-xs text-muted">{t.x.emptyHistory}</div>
          ) : (
            filteredCreators.map((c) => {
              const active = activeCreator.toLowerCase() === c.handle.toLowerCase();
              const avatarBroken = failedAvatars.has(c.handle);
              return (
                <div
                  key={c.handle}
                  onClick={() => handleSelectCreator(c.handle)}
                  className={`group p-2 rounded-lg border transition cursor-pointer flex items-center justify-between gap-2 ${
                    active ? "border-primary bg-primary/10" : "border-transparent hover:bg-secondary"
                  }`}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <div className="w-7 h-7 rounded-full bg-secondary border border-border flex items-center justify-center text-xs font-bold shrink-0 overflow-hidden">
                      {c.avatarUrl && !avatarBroken ? (
                        <img
                          src={proxyThumbUrl(c.avatarUrl)}
                          alt={c.handle}
                          onError={() =>
                            setFailedAvatars((prev) => new Set(prev).add(c.handle))
                          }
                          className="w-full h-full object-cover"
                        />
                      ) : (
                        c.handle.slice(0, 2).toUpperCase()
                      )}
                    </div>
                    <div className="min-w-0">
                      <div className="flex items-center gap-1">
                        <span className="text-xs font-medium truncate">{c.displayName}</span>
                        {c.subscribed && <span className="w-1.5 h-1.5 rounded-full bg-success shrink-0" />}
                      </div>
                      <div className="text-[11px] text-muted truncate font-mono">@{c.handle}</div>
                    </div>
                  </div>
                  <div className="flex items-center gap-1 shrink-0">
                    <span className="px-1.5 py-0.5 rounded text-[11px] font-mono bg-bg border border-border text-muted">
                      {c.mediaCount}
                    </span>
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        handleRemoveCreator(c.handle);
                      }}
                      className="w-5 h-5 rounded hover:bg-error hover:text-white text-muted flex items-center justify-center opacity-70 group-hover:opacity-100 transition cursor-pointer"
                    >
                      <XIcon className="w-3 h-3" />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </aside>

      {/* Right Column: Search, Date Filter & Media Grid */}
      <div className="flex-1 min-w-0 space-y-4">
        <div className="bg-card border border-border rounded-xl p-4 space-y-3">
          <div className="flex flex-col xl:flex-row gap-2.5">
            <div className="relative flex-1">
              <span className="absolute left-3 top-1/2 -translate-y-1/2 text-muted text-sm">@</span>
              <input
                value={inputVal}
                onChange={(e) => setInputVal(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && handleFetch()}
                placeholder={t.x.inputPlaceholder}
                className="w-full pl-8 pr-3 py-2 rounded-lg bg-bg border border-border text-sm focus:outline-none focus:border-primary"
              />
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <button
                onClick={handleFetch}
                disabled={loading}
                className="px-4 py-2 rounded-lg bg-primary text-primary-fg text-sm font-medium hover:opacity-90 disabled:opacity-50 cursor-pointer flex items-center gap-1.5"
              >
                <Search className="w-4 h-4" />
                <span>{loading ? t.x.fetching : t.x.fetchPreview}</span>
              </button>
              {loading && (
                <button
                  onClick={() => api.cancelXFetch().catch(() => {})}
                  className="px-3 py-2 rounded-lg bg-error/15 border border-error/40 text-error text-xs font-medium hover:bg-error/25 cursor-pointer flex items-center gap-1"
                >
                  <Square className="w-3.5 h-3.5" />
                  <span>{settings.language === "zh" ? "停止抓取" : "Cancel"}</span>
                </button>
              )}
              <button
                onClick={() => enqueueItems(filteredMedia)}
                className="px-3.5 py-2 rounded-lg bg-secondary border border-border text-sm font-medium hover:border-primary cursor-pointer flex items-center gap-1.5"
              >
                <Sparkles className="w-4 h-4 text-primary" />
                <span>{t.x.oneClickRange}</span>
              </button>
              <button
                onClick={handleSubscribe}
                className="px-3 py-2 rounded-lg bg-card border border-border text-xs font-medium hover:border-success cursor-pointer flex items-center gap-1"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>{t.x.subscribe}</span>
              </button>
              <button
                onClick={() => setShowBatch((v) => !v)}
                className={`px-3 py-2 rounded-lg border text-xs font-medium cursor-pointer ${
                  showBatch
                    ? "bg-primary/15 border-primary text-primary"
                    : "bg-card border-border hover:border-primary"
                }`}
              >
                {t.batchImport.btn}
              </button>
            </div>
          </div>

          {showBatch && (
            <div className="pt-2 border-t border-border space-y-2">
              <textarea
                rows={3}
                value={batchText}
                onChange={(e) => setBatchText(e.target.value)}
                placeholder={t.batchImport.xPlaceholder}
                className="w-full p-2.5 rounded-lg bg-bg border border-border font-mono text-xs focus:outline-none focus:border-primary"
              />
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-xs text-primary font-mono">{batchProgress}</span>
                <button
                  disabled={loading}
                  onClick={async () => {
                    const lines = batchText
                      .split("\n")
                      .map((l) => l.trim())
                      .filter(Boolean);
                    if (!lines.length) return;
                    setLoading(true);
                    let total = 0;
                    let okCount = 0;
                    const failedTargets: string[] = [];
                    try {
                      for (let i = 0; i < lines.length; i++) {
                        const line = lines[i];
                        setBatchProgress(
                          settings.language === "zh"
                            ? `正在批量抓取 (${i + 1}/${lines.length}): ${line}`
                            : `Fetching (${i + 1}/${lines.length}): ${line}`
                        );
                        try {
                          const res = await api.fetchXMedia({
                            input: line,
                            dateStart: dateStart || undefined,
                            dateEnd: dateEnd || undefined,
                            includeRetweets,
                            includeQuotes,
                            deepSearchMode: deepSearch,
                            maxItems,
                          });
                          total += res.items.length;
                          okCount += 1;
                        } catch (err) {
                          const errStr = String(err);
                          if (errStr.toLowerCase().includes("canceled")) {
                            break;
                          }
                          failedTargets.push(`${line} (${errStr.slice(0, 60)})`);
                        }
                      }
                      onRefreshBootstrap?.().catch(() => {});
                      setActiveCreator("ALL");
                      await refreshHistoryAndCache("ALL");
                      if (failedTargets.length === 0) {
                        setShowBatch(false);
                        setBatchText("");
                        onNotify(`批量抓取完成：${okCount}/${lines.length} 个账号，共 ${total} 项媒体`);
                      } else {
                        onNotify(
                          `批量抓取完成：成功 ${okCount}/${lines.length}（${total} 项），失败 ${failedTargets.length} 个：${failedTargets[0]}`
                        );
                      }
                    } finally {
                      setBatchProgress("");
                      setLoading(false);
                    }
                  }}
                  className="px-3.5 py-1.5 rounded-lg bg-primary text-primary-fg text-xs font-semibold hover:opacity-90 disabled:opacity-50 cursor-pointer"
                >
                  {loading ? t.x.fetching : t.batchImport.runX}
                </button>
              </div>
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 pt-2 border-t border-border text-xs">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-muted">{t.x.dateRange}</span>
              <input
                type="date"
                value={dateStart}
                onChange={(e) => setDateStart(e.target.value)}
                className="px-2 py-1 rounded-md bg-bg border border-border font-mono text-xs"
              />
              <span className="text-muted">{t.x.to}</span>
              <input
                type="date"
                value={dateEnd}
                onChange={(e) => setDateEnd(e.target.value)}
                className="px-2 py-1 rounded-md bg-bg border border-border font-mono text-xs"
              />
              <button onClick={() => setDatePreset("30d")} className="px-2 py-1 rounded bg-secondary cursor-pointer">
                {t.x.preset30d}
              </button>
              <button onClick={() => setDatePreset("year")} className="px-2 py-1 rounded bg-secondary cursor-pointer">
                {t.x.presetYear}
              </button>
              <button onClick={() => setDatePreset("all")} className="px-2 py-1 rounded bg-secondary cursor-pointer">
                {t.x.presetAll}
              </button>
            </div>

            <div className="flex flex-wrap items-center gap-3">
              <div className="inline-flex rounded-lg bg-bg p-0.5 border border-border">
                {(["all", "image", "video", "gif"] as const).map((k) => (
                  <button
                    key={k}
                    onClick={() => setMediaType(k)}
                    className={`px-2.5 py-1 rounded-md cursor-pointer transition ${
                      mediaType === k ? "bg-primary text-primary-fg" : "text-muted"
                    }`}
                  >
                    {k === "all"
                      ? t.x.typeAll
                      : k === "image"
                      ? t.x.typeImage
                      : k === "video"
                      ? t.x.typeVideo
                      : t.x.typeGif}
                  </button>
                ))}
              </div>
              <label className="inline-flex items-center gap-1.5 text-muted cursor-pointer">
                <input
                  type="checkbox"
                  checked={includeRetweets}
                  onChange={(e) => setIncludeRetweets(e.target.checked)}
                  className="accent-primary"
                />
                {t.x.includeRetweets}
              </label>
              <label className="inline-flex items-center gap-1.5 text-muted cursor-pointer">
                <input
                  type="checkbox"
                  checked={includeQuotes}
                  onChange={(e) => setIncludeQuotes(e.target.checked)}
                  className="accent-primary"
                />
                {t.x.includeQuotes}
              </label>
              <label className="inline-flex items-center gap-1.5 text-muted cursor-pointer">
                <input
                  type="checkbox"
                  checked={deepSearch}
                  onChange={(e) => setDeepSearch(e.target.checked)}
                  className="accent-primary"
                />
                {t.x.deepSearch}
              </label>
              <label className="inline-flex items-center gap-1.5 text-muted cursor-pointer">
                <input
                  type="checkbox"
                  checked={skipArchived}
                  onChange={(e) => setSkipArchived(e.target.checked)}
                  className="accent-primary"
                />
                {t.x.skipArchived}
              </label>
              <label className="inline-flex items-center gap-1.5 text-muted">
                <span>{t.x.fetchLimit}</span>
                <select
                  value={maxItems}
                  onChange={(e) => setMaxItems(Number(e.target.value) || 180)}
                  className="px-1.5 py-0.5 rounded bg-bg border border-border font-mono text-xs text-fg"
                >
                  <option value={80}>80</option>
                  <option value={180}>180</option>
                  <option value={500}>500</option>
                  <option value={1000}>1000</option>
                </select>
              </label>
            </div>
          </div>
        </div>

        {/* Active Creator Toolbar */}
        <div className="flex flex-wrap items-center justify-between gap-2 px-1 text-xs">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-semibold text-sm">
              {activeCreator === "ALL" ? t.x.allCreators : `@${activeCreator}`}
            </span>
            <span className="px-2 py-0.5 rounded bg-secondary font-mono text-muted">
              {filteredMedia.length}
            </span>
            {activeScopeMedia.length > 0 && (
              <span className="text-[11px] font-mono text-muted">
                ({t.x.typeVideo} {mediaTypeCounts.video} · {t.x.typeImage} {mediaTypeCounts.image} · {t.x.typeGif} {mediaTypeCounts.gif})
              </span>
            )}
            <span className="hidden sm:inline text-muted">· {t.x.shiftHint}</span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {/* Grid Preview / List View Switcher */}
            <div className="inline-flex rounded-md bg-card p-0.5 border border-border">
              <button
                onClick={() => changeViewMode("grid")}
                title={t.x.viewGrid}
                className={`px-2 py-1 rounded flex items-center gap-1 cursor-pointer transition ${
                  viewMode === "grid" ? "bg-primary text-primary-fg font-medium" : "text-muted hover:text-fg"
                }`}
              >
                <LayoutGrid className="w-3.5 h-3.5" />
                <span className="hidden sm:inline">{t.x.viewGrid}</span>
              </button>
              <button
                onClick={() => changeViewMode("list")}
                title={t.x.viewList}
                className={`px-2 py-1 rounded flex items-center gap-1 cursor-pointer transition ${
                  viewMode === "list" ? "bg-primary text-primary-fg font-medium" : "text-muted hover:text-fg"
                }`}
              >
                <List className="w-3.5 h-3.5" />
                <span className="hidden sm:inline">{t.x.viewList}</span>
              </button>
            </div>

            <button
              onClick={() => setSelectedIds(new Set(filteredMedia.map((m) => m.id)))}
              className="px-2.5 py-1.5 rounded-md bg-card border border-border hover:border-primary cursor-pointer"
            >
              {t.x.selectAll}
            </button>
            <button
              onClick={() =>
                setSelectedIds((prev) => {
                  const next = new Set<string>();
                  filteredMedia.forEach((m) => {
                    if (!prev.has(m.id)) next.add(m.id);
                  });
                  return next;
                })
              }
              className="px-2.5 py-1.5 rounded-md bg-card border border-border hover:border-primary cursor-pointer"
            >
              {t.x.invertSel}
            </button>
            <button
              onClick={() => setSelectedIds(new Set())}
              className="px-2.5 py-1.5 rounded-md bg-card border border-border hover:border-primary cursor-pointer"
            >
              {t.x.clearSel}
            </button>
            <button
              onClick={handleClearCurrentList}
              className={`px-2.5 py-1.5 rounded-md border cursor-pointer transition ${
                confirmClearList
                  ? "bg-error text-white border-error font-semibold"
                  : "bg-card border-border text-error hover:border-error"
              }`}
            >
              {confirmClearList ? t.x.confirmClearList : t.x.clearList}
            </button>
          </div>
        </div>

        {/* Media Preview Grid OR Compact List */}
        {filteredMedia.length === 0 ? (
          <div className="py-16 rounded-xl border border-dashed border-border bg-card text-center space-y-2.5">
            {activeScopeMedia.length > 0 ? (
              <>
                <div className="text-sm font-medium text-fg">
                  {t.x.filteredEmptyHint} ({activeScopeMedia.length})
                </div>
                <div className="text-xs text-muted font-mono">
                  {t.x.typeVideo} {mediaTypeCounts.video} · {t.x.typeImage} {mediaTypeCounts.image} · {t.x.typeGif} {mediaTypeCounts.gif}
                </div>
                <button
                  onClick={() => {
                    setMediaType("all");
                    setDateStart("");
                    setDateEnd("");
                    setSkipArchived(false);
                  }}
                  className="px-3.5 py-1.5 rounded-lg bg-primary text-primary-fg text-xs font-semibold hover:opacity-90 cursor-pointer"
                >
                  {t.x.resetFilters}
                </button>
              </>
            ) : (
              <>
                <div className="text-sm font-medium text-muted">{t.x.emptyList}</div>
                <div className="text-xs text-muted">{t.x.emptyListHint}</div>
              </>
            )}
          </div>
        ) : viewMode === "grid" ? (
          <div className="space-y-3">
            <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 gap-3 select-none">
              {visibleMedia.map((item, idx) => {
                const checked = selectedIds.has(item.id);
                const dur = formatDuration(item.durationSec);
                const thumbBroken = failedThumbs.has(item.id);
                return (
                  <div
                    key={item.id}
                    onClick={(e) => handleCardClick(item, idx, e.shiftKey)}
                    className={`group rounded-xl bg-card border overflow-hidden cursor-pointer transition hover:border-primary ${
                      checked ? "border-primary ring-2 ring-primary/30" : "border-border"
                    }`}
                  >
                    <div className="relative aspect-video bg-bg flex items-center justify-center overflow-hidden">
                      {item.thumbUrl && !thumbBroken ? (
                        <img
                          src={proxyThumbUrl(item.thumbUrl)}
                          alt={item.title}
                          loading="lazy"
                          onError={() => setFailedThumbs((prev) => new Set(prev).add(item.id))}
                          className="w-full h-full object-cover"
                        />
                      ) : item.mediaType === "image" ? (
                        <ImageIcon className="w-7 h-7 text-muted" />
                      ) : (
                        <Film className="w-7 h-7 text-muted" />
                      )}
                      <div className="absolute top-2 left-2 flex items-center gap-1.5">
                        <input
                          type="checkbox"
                          checked={checked}
                          onClick={(e) => e.stopPropagation()}
                          onChange={() => handleCardClick(item, idx, false)}
                          className="w-4 h-4 accent-primary cursor-pointer"
                        />
                        <span className="px-1.5 py-0.5 rounded text-[11px] font-medium bg-bg/85 border border-border">
                          {item.mediaType.toUpperCase()}
                        </span>
                      </div>

                      <div className="absolute top-2 right-2 flex items-center gap-1">
                        {item.archived && (
                          <span className="px-1.5 py-0.5 rounded text-[11px] bg-success/20 text-success font-medium">
                            {t.x.archivedTag}
                          </span>
                        )}
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            setPreviewItem(item);
                          }}
                          title="Preview"
                          className="p-1 rounded-md bg-bg/85 border border-border text-fg opacity-80 group-hover:opacity-100 hover:border-primary cursor-pointer"
                        >
                          <Eye className="w-3.5 h-3.5" />
                        </button>
                      </div>

                      {(dur || item.resolution) && (
                        <span className="absolute bottom-2 right-2 px-1.5 py-0.5 rounded text-[11px] font-mono bg-bg/85 border border-border">
                          {dur ? `${dur}${item.resolution ? " · " : ""}` : ""}
                          {item.resolution}
                        </span>
                      )}
                    </div>
                    <div className="p-3 space-y-1">
                      <div className="text-xs font-medium truncate">
                        {item.title || `@${item.creatorHandle} #${item.tweetId}`}
                      </div>
                      <div className="flex justify-between text-[11px] text-muted font-mono">
                        <span>@{item.creatorHandle}</span>
                        <span>{item.date}</span>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
            {filteredMedia.length > visibleCount && (
              <button
                onClick={() => setVisibleCount((c) => c + 60)}
                className="w-full py-2 rounded-lg bg-card border border-border hover:border-primary text-xs font-medium text-muted hover:text-fg cursor-pointer"
              >
                {settings.language === "zh"
                  ? `加载更多（已显示 ${visibleMedia.length} / ${filteredMedia.length}）`
                  : `Load more (${visibleMedia.length} / ${filteredMedia.length})`}
              </button>
            )}
          </div>
        ) : (
          <div className="space-y-2 select-none">
            {visibleMedia.map((item, idx) => {
              const checked = selectedIds.has(item.id);
              const dur = formatDuration(item.durationSec);
              const thumbBroken = failedThumbs.has(item.id);
              return (
                <div
                  key={item.id}
                  onClick={(e) => handleCardClick(item, idx, e.shiftKey)}
                  className={`flex items-center justify-between gap-3 p-2.5 rounded-xl bg-card border cursor-pointer transition hover:border-primary ${
                    checked ? "border-primary bg-primary/5" : "border-border"
                  }`}
                >
                  <div className="flex items-center gap-3 min-w-0 flex-1">
                    <input
                      type="checkbox"
                      checked={checked}
                      onClick={(e) => e.stopPropagation()}
                      onChange={() => handleCardClick(item, idx, false)}
                      className="w-4 h-4 accent-primary shrink-0 cursor-pointer"
                    />
                    <div className="w-12 h-9 rounded-md bg-bg border border-border overflow-hidden flex items-center justify-center shrink-0">
                      {item.thumbUrl && !thumbBroken ? (
                        <img
                          src={proxyThumbUrl(item.thumbUrl)}
                          alt={item.title}
                          loading="lazy"
                          onError={() => setFailedThumbs((prev) => new Set(prev).add(item.id))}
                          className="w-full h-full object-cover"
                        />
                      ) : item.mediaType === "image" ? (
                        <ImageIcon className="w-4 h-4 text-muted" />
                      ) : (
                        <Film className="w-4 h-4 text-muted" />
                      )}
                    </div>
                    <span className="px-1.5 py-0.5 rounded text-[11px] font-medium bg-secondary text-muted shrink-0">
                      {item.mediaType.toUpperCase()}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="text-xs font-medium truncate">
                        {item.title || `@${item.creatorHandle} #${item.tweetId}`}
                      </div>
                      <div className="text-[11px] text-muted font-mono truncate">
                        @{item.creatorHandle} · {item.date}
                        {dur ? ` · ${dur}` : ""}
                        {item.resolution ? ` · ${item.resolution}` : ""}
                      </div>
                    </div>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    {item.archived && (
                      <span className="px-1.5 py-0.5 rounded text-[11px] bg-success/20 text-success font-medium">
                        {t.x.archivedTag}
                      </span>
                    )}
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        setPreviewItem(item);
                      }}
                      title="Preview"
                      className="p-1.5 rounded-md bg-secondary border border-border hover:border-primary cursor-pointer"
                    >
                      <Eye className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              );
            })}
            {filteredMedia.length > visibleCount && (
              <button
                onClick={() => setVisibleCount((c) => c + 60)}
                className="w-full py-2 rounded-lg bg-card border border-border hover:border-primary text-xs font-medium text-muted hover:text-fg cursor-pointer"
              >
                {settings.language === "zh"
                  ? `加载更多（已显示 ${visibleMedia.length} / ${filteredMedia.length}）`
                  : `Load more (${visibleMedia.length} / ${filteredMedia.length})`}
              </button>
            )}
          </div>
        )}
      </div>

      {/* Floating Batch Bar */}
      {selectedItems.length > 0 && (
        <div className="fixed bottom-4 left-4 right-4 md:left-60 md:right-6 z-20 bg-card/95 backdrop-blur border border-primary/50 rounded-xl px-4 py-3 shadow-lg flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 text-sm">
            <span className="inline-flex items-center justify-center w-6 h-6 rounded-full bg-primary text-primary-fg text-xs font-mono font-bold">
              {selectedItems.length}
            </span>
            <span>
              {t.x.selectedPrefix} {selectedItems.length} {t.x.selectedUnit}
            </span>
          </div>
          <button
            onClick={() => enqueueItems(selectedItems)}
            className="px-4 py-1.5 rounded-lg bg-primary text-primary-fg text-xs font-semibold hover:opacity-90 cursor-pointer flex items-center gap-1.5"
          >
            <Download className="w-3.5 h-3.5" />
            <span>{t.x.enqueueSelected}</span>
          </button>
        </div>
      )}

      {/* Lightbox Full-Size Media & Tweet Detail Modal */}
      {previewItem && (() => {
        const curIdx = filteredMedia.findIndex((m) => m.id === previewItem.id);
        return (
          <div
            onClick={() => setPreviewItem(null)}
            className="fixed inset-0 z-50 bg-black/75 backdrop-blur-xs flex items-center justify-center p-4"
          >
            <div
              onClick={(e) => e.stopPropagation()}
              className="bg-card border border-border rounded-2xl max-w-3xl w-full overflow-hidden shadow-2xl flex flex-col max-h-[90vh]"
            >
              <div className="px-4 py-3 border-b border-border flex items-center justify-between gap-3">
                <div className="flex items-center gap-2 min-w-0 text-xs">
                  <span className="font-semibold">@{previewItem.creatorHandle}</span>
                  <span className="text-muted font-mono">{previewItem.date}</span>
                  {previewItem.resolution && (
                    <span className="px-1.5 py-0.5 rounded bg-secondary font-mono text-muted">
                      {previewItem.resolution}
                    </span>
                  )}
                  {curIdx >= 0 && (
                    <span className="text-muted font-mono">
                      {curIdx + 1} / {filteredMedia.length}
                    </span>
                  )}
                </div>
                <button
                  onClick={() => setPreviewItem(null)}
                  className="p-1 rounded hover:bg-secondary text-muted hover:text-fg cursor-pointer"
                >
                  <XIcon className="w-4 h-4" />
                </button>
              </div>

              <div className="relative bg-bg flex items-center justify-center max-h-[55vh] overflow-hidden p-2">
                {curIdx > 0 && (
                  <button
                    onClick={() => setPreviewItem(filteredMedia[curIdx - 1])}
                    className="absolute left-3 z-10 p-2 rounded-full bg-card/85 border border-border hover:border-primary cursor-pointer"
                  >
                    <ChevronLeft className="w-4 h-4" />
                  </button>
                )}
                {previewItem.mediaType !== "image" &&
                previewItem.mediaUrl.startsWith("http") &&
                !previewItem.mediaUrl.toLowerCase().includes(".m3u8") &&
                !videoPreviewErr ? (
                  <video
                    key={previewItem.id}
                    src={proxyMediaUrl(previewItem.mediaUrl)}
                    poster={previewItem.thumbUrl ? proxyThumbUrl(previewItem.thumbUrl) : undefined}
                    controls
                    autoPlay
                    muted={previewItem.mediaType === "gif"}
                    loop={previewItem.mediaType === "gif"}
                    playsInline
                    onError={() => setVideoPreviewErr(true)}
                    className="max-h-[52vh] max-w-full rounded bg-black"
                  />
                ) : previewItem.thumbUrl || previewItem.mediaType === "image" ? (
                  (() => {
                    const hdUrl =
                      previewItem.mediaType === "image"
                        ? previewItem.mediaUrl
                            .replace("name=orig", "name=large")
                            .replace(":orig", ":large")
                        : previewItem.thumbUrl;
                    const srcUrl =
                      lightboxFallback && previewItem.thumbUrl ? previewItem.thumbUrl : hdUrl || previewItem.thumbUrl;
                    return (
                      <div className="flex flex-col items-center gap-2">
                        <img
                          src={proxyThumbUrl(srcUrl)}
                          alt={previewItem.title}
                          onError={() => {
                            if (!lightboxFallback && previewItem.thumbUrl && srcUrl !== previewItem.thumbUrl) {
                              setLightboxFallback(true);
                            }
                          }}
                          className="max-h-[48vh] max-w-full object-contain rounded"
                        />
                        {previewItem.mediaType !== "image" && (
                          <span className="text-[11px] text-muted">{t.x.videoPreviewFallback}</span>
                        )}
                      </div>
                    );
                  })()
                ) : (
                  <div className="flex flex-col items-center gap-2 my-10">
                    <Film className="w-12 h-12 text-muted" />
                    <span className="text-[11px] text-muted">{t.x.videoPreviewFallback}</span>
                  </div>
                )}
                {curIdx >= 0 && curIdx < filteredMedia.length - 1 && (
                  <button
                    onClick={() => setPreviewItem(filteredMedia[curIdx + 1])}
                    className="absolute right-3 z-10 p-2 rounded-full bg-card/85 border border-border hover:border-primary cursor-pointer"
                  >
                    <ChevronRight className="w-4 h-4" />
                  </button>
                )}
              </div>

              <div className="p-4 space-y-3 border-t border-border">
                <p className="text-xs leading-relaxed whitespace-pre-wrap max-h-28 overflow-y-auto">
                  {previewItem.title || `#${previewItem.tweetId}`}
                </p>
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                  <button
                    onClick={() => {
                      const tweetUrl = `https://x.com/${previewItem.creatorHandle}/status/${previewItem.tweetId}`;
                      if (isTauriRuntime()) {
                        openUrl(tweetUrl).catch(() => {});
                      } else {
                        window.open(tweetUrl, "_blank");
                      }
                    }}
                    className="px-3 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1.5"
                  >
                    <ExternalLink className="w-3.5 h-3.5" />
                    <span>{t.x.previewOpenOriginal}</span>
                  </button>
                  <button
                    onClick={() => {
                      enqueueItems([previewItem]);
                      setPreviewItem(null);
                    }}
                    className="px-4 py-1.5 rounded-lg bg-primary text-primary-fg font-semibold hover:opacity-90 cursor-pointer flex items-center gap-1.5"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>{t.x.enqueueSelected}</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        );
      })()}
    </div>
  );
}
