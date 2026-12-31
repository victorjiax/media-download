import { useEffect, useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { CheckCircle2, Download, FileText, FolderOpen, RefreshCw, ShieldCheck, Upload } from "lucide-react";
import type { Dict } from "../i18n";
import { api, isTauriRuntime } from "../lib/api";
import type { AppSettings, EngineStatusReport, Lang, ThemeMode } from "../types";

interface Props {
  t: Dict;
  settings: AppSettings;
  hasXCookie: boolean;
  hasTgApiHash: boolean;
  onSaveSettings: (s: AppSettings) => Promise<void>;
  onRefreshBootstrap: () => Promise<void>;
  onEnginesChanged?: () => void;
  onNotify: (msg: string) => void;
}

export function SettingsPage({
  t,
  settings,
  hasXCookie,
  hasTgApiHash,
  onSaveSettings,
  onRefreshBootstrap,
  onEnginesChanged,
  onNotify,
}: Props) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [authToken, setAuthToken] = useState("");
  const [ct0, setCt0] = useState("");
  const [tgApiId, setTgApiId] = useState(settings.tgApiId ? String(settings.tgApiId) : "");
  const [tgApiHash, setTgApiHash] = useState("");
  const [engines, setEngines] = useState<EngineStatusReport | null>(null);
  const [installingEngine, setInstallingEngine] = useState<string | null>(null);
  const [engineProgress, setEngineProgress] = useState<{ engine: string; percent: number } | null>(null);
  const [dragActive, setDragActive] = useState(false);

  useEffect(() => {
    setDraft(settings);
    setTgApiId(settings.tgApiId ? String(settings.tgApiId) : "");
  }, [settings]);

  const loadEngines = async () => {
    if (!isTauriRuntime()) return;
    try {
      setEngines(await api.getEngineStatus());
      onEnginesChanged?.();
    } catch (e) {
      onNotify(String(e));
    }
  };

  useEffect(() => {
    loadEngines();
    if (!isTauriRuntime()) return;
    let unsub: (() => void) | undefined;
    api
      .listenEvent<{ engine: string; percent: number }>("engine:download_progress", (p) => {
        setEngineProgress(p.percent >= 100 ? null : { engine: p.engine, percent: p.percent });
      })
      .then((u) => {
        unsub = u;
      });
    return () => unsub?.();
  }, []);

  const handleBrowseDownloadDir = async () => {
    if (!isTauriRuntime()) return;
    try {
      const selected = await openFileDialog({
        directory: true,
        multiple: false,
        defaultPath: draft.downloadDir || undefined,
      });
      if (typeof selected === "string" && selected) {
        setDraft({ ...draft, downloadDir: selected });
      }
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleFileInputCookies = async (file: File | null) => {
    if (!file) return;
    try {
      const text = await file.text();
      await api.saveXCookiesText(text);
      await onRefreshBootstrap();
      onNotify("cookies.txt encrypted & saved (DPAPI)");
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleInstallEngine = async (name: string) => {
    setInstallingEngine(name);
    try {
      const sha = await api.installEngine(name);
      await loadEngines();
      onNotify(`${name} installed (SHA-256: ${sha.slice(0, 12)}...)`);
    } catch (e) {
      onNotify(String(e));
    } finally {
      setInstallingEngine(null);
    }
  };

  const previewPath = draft.namingTemplate
    .replace("{platform}", "X")
    .replace("{author}", "NASA")
    .replace("{YYYY-MM}", "2026-12")
    .replace("{date}", "20261218")
    .replace("{id}", "1991021")
    .replace("{index}", "01")
    .replace("{title}", "Artemis")
    .replace("{ext}", "mp4");

  return (
    <div className="p-4 md:p-5 space-y-4 max-w-5xl pb-12">
      {/* Row 1: Cookie Auth & Telegram API Credentials */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="bg-card border border-border rounded-xl p-4 space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="font-semibold text-sm">{t.settings.cookieTitle}</h3>
            <span
              className={`px-2 py-0.5 rounded-full text-xs font-medium ${
                hasXCookie ? "bg-success/15 text-success" : "bg-warning/15 text-warning"
              }`}
            >
              {hasXCookie ? t.settings.installed : t.settings.missing}
            </span>
          </div>
          <p className="text-xs text-muted leading-relaxed">{t.settings.cookieAbeNote}</p>

          <div className="space-y-2 text-xs">
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="radio"
                checked={draft.cookieMode === "file"}
                onChange={() => setDraft({ ...draft, cookieMode: "file" })}
                className="accent-primary"
              />
              <span>{t.settings.cookieModeFile}</span>
            </label>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="radio"
                checked={draft.cookieMode === "browser"}
                onChange={() => setDraft({ ...draft, cookieMode: "browser" })}
                className="accent-primary"
              />
              <span>{t.settings.cookieModeBrowser}</span>
              <select
                value={draft.cookieBrowser}
                onChange={(e) =>
                  setDraft({ ...draft, cookieBrowser: e.target.value as "firefox" | "chrome" | "edge" })
                }
                className="ml-auto px-2 py-1 rounded bg-bg border border-border text-xs"
              >
                <option value="firefox">Firefox (Recommended)</option>
                <option value="chrome">Chrome</option>
                <option value="edge">Microsoft Edge</option>
              </select>
            </label>
          </div>

          {/* Drag-and-Drop Cookies.txt Dropzone */}
          <label
            onDragOver={(e) => {
              e.preventDefault();
              setDragActive(true);
            }}
            onDragLeave={() => setDragActive(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDragActive(false);
              const file = e.dataTransfer.files?.[0] || null;
              handleFileInputCookies(file);
            }}
            className={`mt-1 flex flex-col items-center justify-center gap-1.5 p-3.5 rounded-xl border border-dashed text-xs cursor-pointer transition ${
              dragActive
                ? "border-primary bg-primary/10 text-primary"
                : "border-border bg-bg/60 text-muted hover:border-primary hover:text-fg"
            }`}
          >
            <Upload className="w-4 h-4 text-primary" />
            <span>{t.settings.importCookiesBtn}</span>
            <input
              type="file"
              accept=".txt"
              className="hidden"
              onChange={(e) => handleFileInputCookies(e.target.files?.[0] || null)}
            />
          </label>

          <div className="pt-2 border-t border-border space-y-2">
            <div className="text-xs font-medium">{t.settings.xTokenTitle}</div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <input
                type="password"
                value={authToken}
                onChange={(e) => setAuthToken(e.target.value)}
                placeholder="auth_token"
                className="px-2.5 py-1.5 rounded-lg bg-bg border border-border font-mono text-xs"
              />
              <input
                type="password"
                value={ct0}
                onChange={(e) => setCt0(e.target.value)}
                placeholder="ct0"
                className="px-2.5 py-1.5 rounded-lg bg-bg border border-border font-mono text-xs"
              />
            </div>
            <button
              onClick={async () => {
                try {
                  await api.saveXTokens(authToken, ct0);
                  setAuthToken("");
                  setCt0("");
                  await onRefreshBootstrap();
                  onNotify("X auth_token + ct0 saved (DPAPI)");
                } catch (e) {
                  onNotify(String(e));
                }
              }}
              className="px-3 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-xs font-medium cursor-pointer"
            >
              {t.settings.saveTokens}
            </button>
          </div>
        </div>

        {/* Telegram API Credentials */}
        <div className="bg-card border border-border rounded-xl p-4 space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="font-semibold text-sm">{t.settings.tgCredTitle}</h3>
            <span
              className={`px-2 py-0.5 rounded-full text-xs font-medium ${
                settings.tgApiId && hasTgApiHash
                  ? "bg-success/15 text-success"
                  : "bg-warning/15 text-warning"
              }`}
            >
              {settings.tgApiId && hasTgApiHash ? t.settings.installed : t.settings.missing}
            </span>
          </div>
          <p className="text-xs text-muted leading-relaxed">{t.settings.tgCredNote}</p>

          <div className="space-y-2 text-xs">
            <input
              value={tgApiId}
              onChange={(e) => setTgApiId(e.target.value)}
              placeholder="API ID (numeric, e.g. 12345678)"
              className="w-full px-3 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
            />
            <input
              type="password"
              value={tgApiHash}
              onChange={(e) => setTgApiHash(e.target.value)}
              placeholder={hasTgApiHash ? "•••••••• (already stored securely)" : "API Hash (32 hex chars)"}
              className="w-full px-3 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
            />
            <button
              onClick={async () => {
                try {
                  await api.saveTgApiCredentials(Number(tgApiId), tgApiHash);
                  setTgApiHash("");
                  await onRefreshBootstrap();
                  onNotify("Telegram API credentials saved (DPAPI)");
                } catch (e) {
                  onNotify(String(e));
                }
              }}
              className="px-3.5 py-1.5 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 cursor-pointer"
            >
              {t.settings.saveTgCred}
            </button>
          </div>

          <div className="pt-3 border-t border-border space-y-2">
            <div className="text-xs font-semibold">{t.settings.proxyLabel}</div>
            <div className="flex gap-2">
              <input
                value={draft.proxyUrl}
                onChange={(e) => setDraft({ ...draft, proxyUrl: e.target.value })}
                placeholder={t.settings.proxyPlaceholder}
                className="flex-1 px-3 py-1.5 rounded-lg bg-bg border border-border font-mono text-xs"
              />
              <button
                onClick={async () => {
                  try {
                    const ms = await api.testProxy(draft.proxyUrl);
                    onNotify(`OK · ${ms}ms`);
                  } catch (e) {
                    onNotify(String(e));
                  }
                }}
                className="px-3 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-xs cursor-pointer shrink-0"
              >
                {t.settings.testProxy}
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Row 2: Storage, Naming, Language, Theme & Tray */}
      <div className="bg-card border border-border rounded-xl p-4 space-y-4">
        <h3 className="font-semibold text-sm">{t.settings.storageTitle}</h3>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
          <div className="space-y-1">
            <label className="text-muted">{t.settings.downloadDir}</label>
            <div className="flex gap-2">
              <input
                value={draft.downloadDir}
                onChange={(e) => setDraft({ ...draft, downloadDir: e.target.value })}
                className="flex-1 px-3 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
              />
              <button
                onClick={handleBrowseDownloadDir}
                className="px-3 py-2 rounded-lg bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1 shrink-0"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>{t.settings.browseFolder}</span>
              </button>
            </div>
          </div>
          <div className="space-y-1">
            <label className="text-muted">{t.settings.namingTemplate}</label>
            <input
              value={draft.namingTemplate}
              onChange={(e) => setDraft({ ...draft, namingTemplate: e.target.value })}
              className="w-full px-3 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
            />
            <div className="text-[11px] text-muted truncate font-mono">
              {draft.downloadDir}/{previewPath}
            </div>
          </div>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3 text-xs">
          <div>
            <label className="block text-muted mb-1">{t.settings.language}</label>
            <select
              value={draft.language}
              onChange={(e) => setDraft({ ...draft, language: e.target.value as Lang })}
              className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border text-xs"
            >
              <option value="zh">简体中文</option>
              <option value="en">English</option>
            </select>
          </div>
          <div>
            <label className="block text-muted mb-1">{t.settings.theme}</label>
            <select
              value={draft.theme}
              onChange={(e) => setDraft({ ...draft, theme: e.target.value as ThemeMode })}
              className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border text-xs"
            >
              <option value="system">{t.settings.themeSystem}</option>
              <option value="light">{t.settings.themeLight}</option>
              <option value="dark">{t.settings.themeDark}</option>
            </select>
          </div>
          <div>
            <label className="block text-muted mb-1">{t.settings.onQueueComplete}</label>
            <select
              value={draft.onQueueComplete}
              onChange={(e) =>
                setDraft({ ...draft, onQueueComplete: e.target.value as "none" | "sleep" | "shutdown" })
              }
              className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border text-xs"
            >
              <option value="none">{t.settings.powerNone}</option>
              <option value="sleep">{t.settings.powerSleep}</option>
              <option value="shutdown">{t.settings.powerShutdown}</option>
            </select>
          </div>
          <div>
            <label className="block text-muted mb-1">Max Concurrent Tasks</label>
            <input
              type="number"
              min={1}
              max={10}
              value={draft.maxConcurrentDownloads}
              onChange={(e) =>
                setDraft({ ...draft, maxConcurrentDownloads: Math.max(1, Number(e.target.value) || 3) })
              }
              className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
            />
          </div>
          <div>
            <label className="block text-muted mb-1">{t.settings.speedLimitLabel}</label>
            <input
              type="number"
              min={0}
              step={256}
              value={draft.speedLimitKbps}
              onChange={(e) =>
                setDraft({ ...draft, speedLimitKbps: Math.max(0, Number(e.target.value) || 0) })
              }
              className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
            />
          </div>
          <div>
            <label className="block text-muted mb-1">TG Parallel Workers</label>
            <input
              type="number"
              min={1}
              max={16}
              value={draft.tgWorkers}
              onChange={(e) => setDraft({ ...draft, tgWorkers: Math.max(1, Math.min(16, Number(e.target.value) || 8)) })}
              className="w-full px-2.5 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
            />
          </div>
        </div>

        <div className="space-y-2 text-xs text-muted">
          <label className="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              checked={draft.notifyOnComplete}
              onChange={(e) => setDraft({ ...draft, notifyOnComplete: e.target.checked })}
              className="accent-primary"
            />
            <span>{t.settings.notifyOnComplete}</span>
          </label>
          <label className="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              checked={draft.exportMetadata}
              onChange={(e) => setDraft({ ...draft, exportMetadata: e.target.checked })}
              className="accent-primary"
            />
            <span>{t.settings.exportMetadata}</span>
          </label>
          <label className="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              checked={draft.gifToRealGif}
              onChange={(e) => setDraft({ ...draft, gifToRealGif: e.target.checked })}
              className="accent-primary"
            />
            <span>{t.settings.gifToRealGif}</span>
          </label>
          <label className="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              checked={draft.closeToTray}
              onChange={(e) => setDraft({ ...draft, closeToTray: e.target.checked })}
              className="accent-primary"
            />
            <span>{t.settings.closeToTray}</span>
          </label>
        </div>

        <div className="flex justify-end">
          <button
            onClick={() => onSaveSettings(draft)}
            className="px-5 py-2 rounded-lg bg-primary text-primary-fg text-xs font-semibold hover:opacity-90 cursor-pointer flex items-center gap-1.5"
          >
            <CheckCircle2 className="w-4 h-4" />
            <span>{t.settings.saveAll}</span>
          </button>
        </div>
      </div>

      {/* Row 3: External Engine Manager (All 3 engines auto-installable!) */}
      <div className="bg-card border border-border rounded-xl p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="font-semibold text-sm">{t.settings.engineTitle}</h3>
            <p className="text-xs text-muted mt-0.5">{t.settings.engineNote}</p>
          </div>
          <button
            onClick={loadEngines}
            className="px-3 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-xs cursor-pointer flex items-center gap-1.5"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            <span>{t.settings.refreshEngines}</span>
          </button>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5 text-xs">
          {engines &&
            [engines.ytdlp, engines.gallerydl, engines.ffmpeg, engines.tgEngine].map((eng) => {
              const dlPct = engineProgress?.engine === eng.name ? engineProgress.percent : null;
              return (
                <div
                  key={eng.name}
                  className="p-3 rounded-lg bg-bg border border-border space-y-2"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="font-semibold font-mono">{eng.name}</span>
                        <span
                          className={`px-1.5 py-0.5 rounded text-[11px] ${
                            eng.installed ? "bg-success/15 text-success" : "bg-error/15 text-error"
                          }`}
                        >
                          {eng.installed ? eng.version || t.settings.installed : t.settings.missing}
                        </span>
                      </div>
                      <div className="text-[11px] text-muted mt-0.5 truncate">{eng.license}</div>
                    </div>
                    {(eng.name === "yt-dlp" || eng.name === "gallery-dl" || eng.name === "ffmpeg") && (
                      <button
                        onClick={() => handleInstallEngine(eng.name)}
                        disabled={installingEngine !== null}
                        className="px-2.5 py-1.5 rounded-md bg-secondary border border-border hover:border-primary text-xs cursor-pointer shrink-0 flex items-center gap-1"
                      >
                        <Download className="w-3.5 h-3.5" />
                        <span>
                          {installingEngine === eng.name
                            ? dlPct !== null
                              ? `${dlPct.toFixed(0)}%`
                              : "..."
                            : t.settings.installOrUpdate}
                        </span>
                      </button>
                    )}
                  </div>
                  {dlPct !== null && (
                    <div className="w-full h-1.5 rounded-full bg-secondary overflow-hidden">
                      <div
                        className="h-full bg-primary transition-all duration-200"
                        style={{ width: `${Math.min(100, Math.max(2, dlPct))}%` }}
                      />
                    </div>
                  )}
                </div>
              );
            })}
        </div>
      </div>

      {/* Row 4: Sanitized Diagnostic Log Exporter */}
      <div className="bg-card border border-border rounded-xl p-4 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <ShieldCheck className="w-5 h-5 text-primary shrink-0" />
          <div>
            <div className="text-sm font-semibold">{t.settings.diagTitle}</div>
            <div className="text-xs text-muted">{t.settings.exportLogs}</div>
          </div>
        </div>
        <button
          onClick={async () => {
            try {
              const path = await api.exportSanitizedLogs();
              onNotify(`Saved: ${path}`);
            } catch (e) {
              onNotify(String(e));
            }
          }}
          className="px-3.5 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-xs font-medium cursor-pointer flex items-center gap-1.5"
        >
          <FileText className="w-3.5 h-3.5" />
          <span>Export Log</span>
        </button>
      </div>
    </div>
  );
}
