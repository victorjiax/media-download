import { useEffect, useState } from "react";
import { ChevronDown, ChevronUp, Download, Globe, Music, Radio, SlidersHorizontal, Square } from "lucide-react";
import type { Dict } from "../i18n";
import { api, proxyThumbUrl } from "../lib/api";
import type { EnqueueTaskRequest, WebInspectResult } from "../types";

interface Props {
  t: Dict;
  prefillUrl?: string;
  onConsumePrefill?: () => void;
  onNotify: (msg: string) => void;
  onNavigateQueue: () => void;
}

export function WebStreamPage({
  t,
  prefillUrl,
  onConsumePrefill,
  onNotify,
  onNavigateQueue,
}: Props) {
  const [url, setUrl] = useState("");
  const [useCookies, setUseCookies] = useState(true);
  const [showAdv, setShowAdv] = useState(false);
  const [showBatch, setShowBatch] = useState(false);
  const [batchUrls, setBatchUrls] = useState("");
  const [referer, setReferer] = useState("");
  const [userAgent, setUserAgent] = useState("");

  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<WebInspectResult | null>(null);
  const [mode, setMode] = useState<"merge" | "audio" | "both">("merge");
  const [videoFormat, setVideoFormat] = useState("");
  const [audioFormat, setAudioFormat] = useState("");
  const [audioCodec, setAudioCodec] = useState<"m4a" | "mp3" | "flac" | "wav">("m4a");
  const [embedMetadata, setEmbedMetadata] = useState(true);
  const [downloadSubs, setDownloadSubs] = useState(false);
  const [selectedPlaylistIdx, setSelectedPlaylistIdx] = useState<Set<number>>(new Set());

  useEffect(() => {
    if (prefillUrl) {
      setUrl(prefillUrl);
      onConsumePrefill?.();
    }
  }, [prefillUrl, onConsumePrefill]);

  const handleInspect = async () => {
    if (!url.trim()) return;
    setLoading(true);
    try {
      const res = await api.inspectWebUrl({
        url: url.trim(),
        useCookies,
        referer: referer.trim() || undefined,
        userAgent: userAgent.trim() || undefined,
      });
      setResult(res);
      setVideoFormat(res.videoFormats[0]?.formatId || "");
      setAudioFormat(res.audioFormats[0]?.formatId || "");
      if (res.isPlaylist) {
        setSelectedPlaylistIdx(new Set(res.playlistEntries.map((e) => e.index)));
      }
    } catch (e) {
      onNotify(String(e));
    } finally {
      setLoading(false);
    }
  };

  const handleEnqueue = async () => {
    if (!result) return;
    const baseOpts = {
      mode,
      videoFormat,
      audioFormat,
      audioCodec,
      embedMetadata,
      downloadSubs,
      useCookies,
      referer: referer.trim() || undefined,
      userAgent: userAgent.trim() || undefined,
      caption: result.description,
    };

    const requests: EnqueueTaskRequest[] = [];
    if (result.isPlaylist) {
      const playlistOpts = {
        ...baseOpts,
        videoFormat: "",
        audioFormat: "",
      };
      const chosen = result.playlistEntries.filter((e) => selectedPlaylistIdx.has(e.index));
      for (const entry of chosen) {
        requests.push({
          platform: "WEB",
          engine: mode === "audio" ? `yt-dlp · ${audioCodec.toUpperCase()}` : "yt-dlp + FFmpeg",
          title: entry.title,
          author: result.uploader || result.site,
          sourceUrl: entry.url,
          archiveKey: `WEB:${result.site}:${entry.id}`,
          mediaId: entry.id || String(entry.index),
          ext: mode === "audio" ? audioCodec : "mp4",
          isLivestream: false,
          payload: playlistOpts,
        });
      }
    } else {
      requests.push({
        platform: "WEB",
        engine:
          mode === "audio"
            ? `yt-dlp · ${audioCodec.toUpperCase()}`
            : mode === "both"
            ? "yt-dlp · Video + Audio"
            : "yt-dlp + FFmpeg",
        title: result.title,
        author: result.uploader || result.site,
        sourceUrl: result.webpageUrl || url.trim(),
        archiveKey: result.isLive ? undefined : `WEB:${result.site}:${result.id}`,
        mediaId: result.id || String(Date.now()),
        ext: mode === "audio" ? audioCodec : "mp4",
        isLivestream: result.isLive,
        payload: baseOpts,
      });
    }

    if (!requests.length) return;
    try {
      const created = await api.enqueueDownloads(requests);
      onNotify(`+${created.length}`);
      onNavigateQueue();
    } catch (e) {
      onNotify(String(e));
    }
  };

  return (
    <div className="p-4 md:p-5 space-y-4">
      <div className="bg-card border border-border rounded-xl p-4 space-y-3">
        <div className="flex items-start justify-between gap-2">
          <div>
            <h2 className="text-sm font-semibold flex items-center gap-2">
              <Globe className="w-4 h-4 text-primary" />
              <span>{t.web.title}</span>
            </h2>
            <p className="text-xs text-muted mt-1">{t.web.subtitle}</p>
          </div>
          <span className="px-2 py-0.5 rounded bg-secondary text-muted font-mono text-xs shrink-0">
            yt-dlp + FFmpeg
          </span>
        </div>

        <div className="flex flex-col sm:flex-row gap-2">
          <input
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && handleInspect()}
            placeholder={t.web.placeholder}
            className="flex-1 px-3 py-2 rounded-lg bg-bg border border-border text-sm focus:outline-none focus:border-primary"
          />
          <button
            onClick={handleInspect}
            disabled={loading}
            className="px-4 py-2 rounded-lg bg-primary text-primary-fg text-sm font-medium hover:opacity-90 disabled:opacity-50 cursor-pointer shrink-0"
          >
            {loading ? t.web.inspecting : t.web.inspect}
          </button>
          {loading && (
            <button
              onClick={() => api.cancelWebInspect().catch(() => {})}
              className="px-3 py-2 rounded-lg bg-error/15 border border-error/40 text-error text-xs font-medium hover:bg-error/25 cursor-pointer flex items-center gap-1 shrink-0"
            >
              <Square className="w-3.5 h-3.5" />
              <span>{t.web.cancelInspect}</span>
            </button>
          )}
          <button
            onClick={() => setShowBatch((v) => !v)}
            className={`px-3 py-2 rounded-lg border text-xs font-medium cursor-pointer shrink-0 ${
              showBatch
                ? "bg-primary/15 border-primary text-primary"
                : "bg-secondary border-border hover:border-primary"
            }`}
          >
            {t.batchImport.btn}
          </button>
        </div>

        {showBatch && (
          <div className="pt-2 border-t border-border space-y-2">
            <textarea
              rows={3}
              value={batchUrls}
              onChange={(e) => setBatchUrls(e.target.value)}
              placeholder={t.batchImport.webPlaceholder}
              className="w-full p-2.5 rounded-lg bg-bg border border-border font-mono text-xs focus:outline-none focus:border-primary"
            />
            <div className="flex justify-end">
              <button
                onClick={async () => {
                  const lines = batchUrls
                    .split("\n")
                    .map((l) => l.trim())
                    .filter(Boolean);
                  if (!lines.length) return;
                  const reqs: EnqueueTaskRequest[] = lines.map((line, i) => ({
                    platform: "WEB",
                    engine: mode === "audio" ? `yt-dlp · ${audioCodec.toUpperCase()}` : "yt-dlp + FFmpeg",
                    title: line,
                    author: "BatchWeb",
                    sourceUrl: line,
                    mediaId: `${Date.now()}_${i}`,
                    ext: mode === "audio" ? audioCodec : "mp4",
                    isLivestream: false,
                    payload: {
                      mode,
                      audioCodec,
                      embedMetadata,
                      downloadSubs,
                      useCookies,
                      useAutoTitle: true,
                      referer: referer.trim() || undefined,
                      userAgent: userAgent.trim() || undefined,
                    },
                  }));
                  try {
                    const created = await api.enqueueDownloads(reqs);
                    setBatchUrls("");
                    setShowBatch(false);
                    onNotify(`+${created.length}`);
                    onNavigateQueue();
                  } catch (e) {
                    onNotify(String(e));
                  }
                }}
                className="px-3.5 py-1.5 rounded-lg bg-primary text-primary-fg text-xs font-semibold hover:opacity-90 cursor-pointer"
              >
                {t.batchImport.runWeb}
              </button>
            </div>
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
          <label className="inline-flex items-center gap-1.5 cursor-pointer">
            <input
              type="checkbox"
              checked={useCookies}
              onChange={(e) => setUseCookies(e.target.checked)}
              className="accent-primary"
            />
            {t.web.useCookies}
          </label>
          <button
            onClick={() => setShowAdv((v) => !v)}
            className="inline-flex items-center gap-1 hover:text-fg cursor-pointer"
          >
            <SlidersHorizontal className="w-3.5 h-3.5" />
            <span>{t.web.advHeaders}</span>
            {showAdv ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
          </button>
        </div>

        {showAdv && (
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 pt-2 border-t border-border text-xs">
            <input
              value={referer}
              onChange={(e) => setReferer(e.target.value)}
              placeholder={t.web.refererPlaceholder}
              className="px-3 py-1.5 rounded-lg bg-bg border border-border font-mono text-xs"
            />
            <input
              value={userAgent}
              onChange={(e) => setUserAgent(e.target.value)}
              placeholder={t.web.uaPlaceholder}
              className="px-3 py-1.5 rounded-lg bg-bg border border-border font-mono text-xs"
            />
          </div>
        )}
      </div>

      {/* Parsed Stream Result */}
      {result && (
        <div className="bg-card border border-border rounded-xl p-4 space-y-4">
          <div className="flex flex-col md:flex-row gap-4">
            <div className="w-full md:w-64 aspect-video rounded-lg bg-bg border border-border overflow-hidden relative shrink-0 flex items-center justify-center">
              {result.thumbnail ? (
                <img
                  src={proxyThumbUrl(result.thumbnail)}
                  alt={result.title}
                  className="w-full h-full object-cover"
                />
              ) : (
                <Music className="w-8 h-8 text-muted" />
              )}
              <span className="absolute top-2 left-2 px-2 py-0.5 rounded bg-bg/85 border border-border text-xs font-medium">
                {result.site}
              </span>
            </div>

            <div className="flex-1 min-w-0 space-y-3">
              <div>
                <h3 className="font-semibold text-sm leading-snug">{result.title}</h3>
                <p className="text-xs text-muted mt-1">
                  {result.uploader} {result.uploadDate ? `· ${result.uploadDate}` : ""}
                </p>
                {result.isLive && (
                  <div className="mt-2 inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-error/15 text-error text-xs font-medium">
                    <Radio className="w-3.5 h-3.5" />
                    <span>{t.web.liveBadge}</span>
                  </div>
                )}
              </div>

              {/* Mode Switcher */}
              <div className="inline-flex rounded-lg bg-bg p-1 border border-border text-xs">
                {(["merge", "audio", "both"] as const).map((m) => (
                  <button
                    key={m}
                    onClick={() => setMode(m)}
                    className={`px-3 py-1.5 rounded-md font-medium cursor-pointer transition ${
                      mode === m ? "bg-primary text-primary-fg" : "text-muted"
                    }`}
                  >
                    {m === "merge" ? t.web.modeMerge : m === "audio" ? t.web.modeAudio : t.web.modeBoth}
                  </button>
                ))}
              </div>

              {/* Format Pickers */}
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
                <div className={mode === "audio" ? "opacity-40 pointer-events-none" : ""}>
                  <label className="block text-muted mb-1">{t.web.videoTrack}</label>
                  <select
                    value={videoFormat}
                    onChange={(e) => setVideoFormat(e.target.value)}
                    className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
                  >
                    <option value="">Best Video (Auto)</option>
                    {result.videoFormats.map((f) => (
                      <option key={f.formatId} value={f.formatId}>
                        {f.label}
                      </option>
                    ))}
                  </select>
                </div>

                <div>
                  <label className="block text-muted mb-1">{t.web.audioTrack}</label>
                  <select
                    value={audioFormat}
                    onChange={(e) => setAudioFormat(e.target.value)}
                    className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
                  >
                    <option value="">Best Audio (Auto)</option>
                    {result.audioFormats.map((f) => (
                      <option key={f.formatId} value={f.formatId}>
                        {f.label}
                      </option>
                    ))}
                  </select>
                </div>

                <div>
                  <label className="block text-muted mb-1">{t.web.audioFormat}</label>
                  <select
                    value={audioCodec}
                    onChange={(e) => setAudioCodec(e.target.value as "m4a" | "mp3" | "flac" | "wav")}
                    className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
                  >
                    <option value="m4a">M4A (AAC / Fast)</option>
                    <option value="mp3">MP3 (320kbps)</option>
                    <option value="flac">FLAC (Lossless)</option>
                    <option value="wav">WAV (Uncompressed)</option>
                  </select>
                </div>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-border text-xs">
                <div className="flex flex-wrap items-center gap-3 text-muted">
                  <label className="inline-flex items-center gap-1.5 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={embedMetadata}
                      onChange={(e) => setEmbedMetadata(e.target.checked)}
                      className="accent-primary"
                    />
                    {t.web.embedMeta}
                  </label>
                  <label className="inline-flex items-center gap-1.5 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={downloadSubs}
                      onChange={(e) => setDownloadSubs(e.target.checked)}
                      className="accent-primary"
                    />
                    {t.web.downloadSubs}
                  </label>
                </div>

                <button
                  onClick={handleEnqueue}
                  className="px-4 py-2 rounded-lg bg-primary text-primary-fg font-semibold hover:opacity-90 cursor-pointer flex items-center gap-1.5"
                >
                  <Download className="w-3.5 h-3.5" />
                  <span>{t.web.startDownload}</span>
                </button>
              </div>
            </div>
          </div>

          {/* Playlist / Multi-P Checklist */}
          {result.isPlaylist && result.playlistEntries.length > 0 && (
            <div className="pt-3 border-t border-border space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                <span className="font-semibold">{t.web.playlistTitle}</span>
                <div className="flex items-center gap-2">
                  <span className="font-mono text-muted">
                    {selectedPlaylistIdx.size} / {result.playlistEntries.length}
                  </span>
                  <button
                    onClick={async () => {
                      try {
                        await api.addSubscription("WEB", result.webpageUrl || url.trim(), result.title);
                        onNotify(`+ ${result.title}`);
                      } catch (e) {
                        onNotify(String(e));
                      }
                    }}
                    className="px-2.5 py-1 rounded-md bg-secondary border border-border hover:border-success cursor-pointer"
                  >
                    + {t.web.subscribePlaylist}
                  </button>
                </div>
              </div>
              <div className="max-h-60 overflow-y-auto space-y-1.5 pr-1">
                {result.playlistEntries.map((entry) => {
                  const checked = selectedPlaylistIdx.has(entry.index);
                  return (
                    <label
                      key={entry.index}
                      className="flex items-center justify-between gap-3 p-2 rounded-lg bg-bg border border-border text-xs cursor-pointer hover:border-primary"
                    >
                      <span className="flex items-center gap-2 min-w-0">
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() =>
                            setSelectedPlaylistIdx((prev) => {
                              const next = new Set(prev);
                              if (next.has(entry.index)) next.delete(entry.index);
                              else next.add(entry.index);
                              return next;
                            })
                          }
                          className="accent-primary"
                        />
                        <span className="font-mono text-muted">#{entry.index}</span>
                        <span className="truncate">{entry.title}</span>
                      </span>
                    </label>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
