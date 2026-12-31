import { useEffect, useMemo, useState } from "react";
import {
  Download,
  Film,
  Image as ImageIcon,
  Plus,
  Search,
  Sparkles,
  Trash2,
  X as XIcon,
} from "lucide-react";
import type { Dict } from "../i18n";
import { api, isTauriRuntime, proxyThumbUrl } from "../lib/api";
import type { AppSettings, EnqueueTaskRequest, XCreatorHistory, XMediaItem } from "../types";

interface Props {
  t: Dict;
  settings: AppSettings;
  prefillUrl?: string;
  onConsumePrefill?: () => void;
  onNotify: (msg: string) => void;
  onNavigateQueue: () => void;
}

export function XPage({
  t,
  settings,
  prefillUrl,
  onConsumePrefill,
  onNotify,
  onNavigateQueue,
}: Props) {
  const [creators, setCreators] = useState<XCreatorHistory[]>([]);
  const [mediaItems, setMediaItems] = useState<XMediaItem[]>([]);
  const [activeCreator, setActiveCreator] = useState<string>("ALL");
  const [historyQuery, setHistoryQuery] = useState("");

  const [inputVal, setInputVal] = useState("");
  const [dateStart, setDateStart] = useState("");
  const [dateEnd, setDateEnd] = useState("");
  const [mediaType, setMediaType] = useState<"all" | "image" | "video" | "gif">("all");
  const [includeRetweets, setIncludeRetweets] = useState(false);
  const [deepSearch, setDeepSearch] = useState(false);
  const [skipArchived, setSkipArchived] = useState(settings.skipArchived);

  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(false);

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

  const filteredCreators = useMemo(() => {
    const q = historyQuery.trim().toLowerCase();
    if (!q) return creators;
    return creators.filter(
      (c) => c.handle.toLowerCase().includes(q) || c.displayName.toLowerCase().includes(q)
    );
  }, [creators, historyQuery]);

  const filteredMedia = useMemo(() => {
    return mediaItems.filter((item) => {
      if (activeCreator !== "ALL" && item.creatorHandle.toLowerCase() !== activeCreator.toLowerCase()) {
        return false;
      }
      if (mediaType !== "all" && item.mediaType !== mediaType) return false;
      if (dateStart && item.date && item.date < dateStart) return false;
      if (dateEnd && item.date && item.date > dateEnd) return false;
      if (skipArchived && item.archived) return false;
      return true;
    });
  }, [mediaItems, activeCreator, mediaType, dateStart, dateEnd, skipArchived]);

  const handleFetch = async () => {
    if (!inputVal.trim()) return;
    setLoading(true);
    try {
      const res = await api.fetchXMedia({
        input: inputVal.trim(),
        dateStart: dateStart || undefined,
        dateEnd: dateEnd || undefined,
        includeRetweets,
        deepSearchMode: deepSearch,
        maxItems: 180,
      });
      setActiveCreator(res.handle);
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

  const toggleItem = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const enqueueItems = async (itemsToQueue: XMediaItem[]) => {
    if (!itemsToQueue.length) return;
    const reqs: EnqueueTaskRequest[] = itemsToQueue.map((item) => ({
      platform: "X",
      engine: item.mediaType === "image" ? "gallery-dl · orig" : "direct · MP4",
      title: item.title || `@${item.creatorHandle} #${item.tweetId}`,
      author: item.creatorHandle,
      sourceUrl: item.mediaUrl,
      archiveKey: `X:${item.id}`,
      mediaId: item.id,
      ext: item.mediaType === "image" ? "jpg" : "mp4",
      isLivestream: false,
      payload: {
        directMedia: true,
        isGif: item.mediaType === "gif",
        caption: item.title,
      },
    }));
    try {
      const created = await api.enqueueDownloads(reqs);
      onNotify(`+${created.length}`);
      onNavigateQueue();
    } catch (e) {
      onNotify(String(e));
    }
  };

  const selectedItems = filteredMedia.filter((m) => selectedIds.has(m.id));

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
            className="text-xs text-muted hover:text-error transition cursor-pointer flex items-center gap-1"
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>{t.x.clearHistory}</span>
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
          <span className="font-mono text-muted">{mediaItems.length}</span>
        </button>

        <div className="space-y-1.5 max-h-[420px] overflow-y-auto pr-0.5">
          {filteredCreators.length === 0 ? (
            <div className="py-6 text-center text-xs text-muted">{t.x.emptyHistory}</div>
          ) : (
            filteredCreators.map((c) => {
              const active = activeCreator.toLowerCase() === c.handle.toLowerCase();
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
                      {c.avatarUrl ? (
                        <img
                          src={proxyThumbUrl(c.avatarUrl)}
                          alt={c.handle}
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
            </div>
          </div>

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
            </div>
          </div>
        </div>

        {/* Active Creator Toolbar */}
        <div className="flex flex-wrap items-center justify-between gap-2 px-1 text-xs">
          <div className="flex items-center gap-2">
            <span className="font-semibold text-sm">
              {activeCreator === "ALL" ? t.x.allCreators : `@${activeCreator}`}
            </span>
            <span className="px-2 py-0.5 rounded bg-secondary font-mono text-muted">
              {filteredMedia.length}
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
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
              className="px-2.5 py-1.5 rounded-md bg-card border border-border text-error hover:border-error cursor-pointer"
            >
              {t.x.clearList}
            </button>
          </div>
        </div>

        {/* Media Grid */}
        {filteredMedia.length === 0 ? (
          <div className="py-16 rounded-xl border border-dashed border-border bg-card text-center space-y-1.5">
            <div className="text-sm font-medium text-muted">{t.x.emptyList}</div>
            <div className="text-xs text-muted">{t.x.emptyListHint}</div>
          </div>
        ) : (
          <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 gap-3">
            {filteredMedia.map((item) => {
              const checked = selectedIds.has(item.id);
              return (
                <div
                  key={item.id}
                  onClick={() => toggleItem(item.id)}
                  className={`rounded-xl bg-card border overflow-hidden cursor-pointer transition hover:border-primary ${
                    checked ? "border-primary ring-2 ring-primary/30" : "border-border"
                  }`}
                >
                  <div className="relative aspect-video bg-bg flex items-center justify-center overflow-hidden">
                    {item.thumbUrl ? (
                      <img
                        src={proxyThumbUrl(item.thumbUrl)}
                        alt={item.title}
                        loading="lazy"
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
                        onChange={() => toggleItem(item.id)}
                        className="w-4 h-4 accent-primary cursor-pointer"
                      />
                      <span className="px-1.5 py-0.5 rounded text-[11px] font-medium bg-bg/85 border border-border">
                        {item.mediaType.toUpperCase()}
                      </span>
                    </div>
                    {item.archived && (
                      <span className="absolute top-2 right-2 px-1.5 py-0.5 rounded text-[11px] bg-success/20 text-success font-medium">
                        {t.x.archivedTag}
                      </span>
                    )}
                    {item.resolution && (
                      <span className="absolute bottom-2 right-2 px-1.5 py-0.5 rounded text-[11px] font-mono bg-bg/85 border border-border">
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
    </div>
  );
}
