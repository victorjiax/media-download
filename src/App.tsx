import { useCallback, useEffect, useState } from "react";
import {
  Archive,
  ClipboardCheck,
  Download,
  Globe,
  RefreshCw,
  Send,
  Settings,
  ShieldAlert,
} from "lucide-react";
import { getDict } from "./i18n";
import { api, formatSpeed, isTauriRuntime } from "./lib/api";
import { QueuePage } from "./pages/QueuePage";
import { SettingsPage } from "./pages/SettingsPage";
import { SubscriptionsPage } from "./pages/SubscriptionsPage";
import { TelegramPage } from "./pages/TelegramPage";
import { VaultPage } from "./pages/VaultPage";
import { WebStreamPage } from "./pages/WebStreamPage";
import { XPage } from "./pages/XPage";
import type { AppBootstrapInfo, AppSettings, DownloadTaskRecord, NavPage } from "./types";

export const DEFAULT_TG_GUEST_PROXIES = [
  {
    name: "Telegram Web Preview (t.me/s)",
    urlTemplate: "https://t.me/s/{channel}/{id}",
    kind: "mirror" as const,
    enabled: true,
  },
  {
    name: "TelegramDownloader",
    urlTemplate: "https://telegramdownloader.net/",
    kind: "web" as const,
    enabled: true,
  },
  {
    name: "DownloadVideos365 (TG)",
    urlTemplate: "https://www.downloadvideos365.com/en/Telegram",
    kind: "web" as const,
    enabled: true,
  },
];

const DEFAULT_SETTINGS: AppSettings = {
  downloadDir: "Downloads/MediaDownload",
  namingTemplate: "{platform}/{author}/{YYYY-MM}/{date}_{id}_{index}.{ext}",
  proxyUrl: "",
  maxConcurrentDownloads: 3,
  speedLimitKbps: 0,
  xRequestDelayMs: 1200,
  tgWorkers: 8,
  clipboardWatch: true,
  closeToTray: true,
  notifyOnComplete: true,
  onQueueComplete: "none",
  language: "zh",
  theme: "system",
  exportMetadata: false,
  gifToRealGif: false,
  skipArchived: true,
  disclaimerAccepted: false,
  cookieMode: "file",
  cookieBrowser: "firefox",
  tgApiId: null,
  tgGuestProxies: DEFAULT_TG_GUEST_PROXIES,
  customYtdlpPath: "",
  customGallerydlPath: "",
  customFfmpegPath: "",
};

export function App() {
  const [page, setPage] = useState<NavPage>("x");
  const [bootstrap, setBootstrap] = useState<AppBootstrapInfo>({
    settings: DEFAULT_SETTINGS,
    isPortable: false,
    dataDir: "",
    archiveCount: 0,
    hasXCookie: false,
    hasTgApiHash: false,
  });
  const [tasks, setTasks] = useState<DownloadTaskRecord[]>([]);
  const [toast, setToast] = useState<string>("");
  const [clipboardAlert, setClipboardAlert] = useState<{ url: string; platform: "X" | "TG" | "WEB" } | null>(null);
  const [prefill, setPrefill] = useState<{ target: NavPage; url: string } | null>(null);
  const [missingEngines, setMissingEngines] = useState<string[]>([]);
  const [bannerDismissed, setBannerDismissed] = useState(false);
  const [initingEngines, setInitingEngines] = useState(false);
  const [engineDlProgress, setEngineDlProgress] = useState<{ engine: string; percent: number } | null>(null);
  const [shutdownCountdown, setShutdownCountdown] = useState<number | null>(null);

  const settings = bootstrap.settings;
  const t = getDict(settings.language);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? "" : cur)), 3200);
  }, []);

  const refreshEngineBanner = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const report = await api.getEngineStatus();
      const missing: string[] = [];
      if (!report.ytdlp.installed) missing.push("yt-dlp");
      if (!report.gallerydl.installed) missing.push("gallery-dl");
      if (!report.ffmpeg.installed) missing.push("ffmpeg");
      setMissingEngines(missing);
    } catch {
      // ignore probe failure
    }
  }, []);

  const handleInitMissingEngines = async () => {
    setInitingEngines(true);
    try {
      for (const name of missingEngines) {
        await api.installEngine(name);
      }
      await refreshEngineBanner();
      showToast(settings.language === "zh" ? "缺失引擎已全部安装完成" : "All missing engines installed");
    } catch (e) {
      showToast(String(e));
    } finally {
      setInitingEngines(false);
      setEngineDlProgress(null);
    }
  };

  const refreshBootstrap = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const info = await api.getBootstrapInfo();
      setBootstrap(info);
      refreshEngineBanner();
    } catch (e) {
      showToast(String(e));
    }
  }, [showToast, refreshEngineBanner]);

  const refreshTasks = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      setTasks(await api.listDownloadTasks());
    } catch {
      // ignore transient error
    }
  }, []);

  // Countdown tick for cancelable Windows shutdown grace timer
  useEffect(() => {
    if (shutdownCountdown === null || shutdownCountdown <= 0) return;
    const id = setInterval(() => {
      setShutdownCountdown((c) => (c !== null && c > 1 ? c - 1 : null));
    }, 1000);
    return () => clearInterval(id);
  }, [shutdownCountdown !== null]);

  // Theme sync (System / Light / Dark)
  useEffect(() => {
    const apply = () => {
      const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
      const isDark = settings.theme === "dark" || (settings.theme === "system" && prefersDark);
      document.documentElement.classList.toggle("dark", isDark);
    };
    apply();
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [settings.theme]);

  useEffect(() => {
    refreshBootstrap();
    refreshTasks();
    if (!isTauriRuntime()) return;

    const unsubs: Array<() => void> = [];
    api
      .listenEvent<DownloadTaskRecord>("queue:updated", (updated) => {
        setTasks((prev) => {
          const idx = prev.findIndex((x) => x.id === updated.id);
          if (idx === -1) return [updated, ...prev];
          const copy = [...prev];
          copy[idx] = updated;
          return copy;
        });
      })
      .then((u) => unsubs.push(u));

    api
      .listenEvent<{ task_id: string; downloaded: number; total: number; speed_bps: number; percent: number }>(
        "tg:progress",
        (p) => {
          setTasks((prev) =>
            prev.map((item) =>
              item.id === p.task_id
                ? {
                    ...item,
                    progress: p.percent,
                    speedBps: p.speed_bps,
                    downloadedBytes: p.downloaded,
                    sizeBytes: p.total,
                  }
                : item
            )
          );
        }
      )
      .then((u) => unsubs.push(u));

    api
      .listenEvent<{ engine: string; percent: number }>("engine:download_progress", (p) => {
        setEngineDlProgress(p.percent >= 100 ? null : { engine: p.engine, percent: p.percent });
      })
      .then((u) => unsubs.push(u));

    api
      .listenEvent<{ url: string; platform: "X" | "TG" | "WEB" }>("clipboard:url_detected", (ev) => {
        setClipboardAlert(ev);
      })
      .then((u) => unsubs.push(u));

    api
      .listenEvent<{ lastTitle: string; onQueueComplete: string; notifyOnComplete?: boolean }>(
        "queue:all_completed",
        (ev) => {
          refreshBootstrap();
          if (ev.notifyOnComplete !== false && typeof Notification !== "undefined") {
            const sendNotif = () => {
              new Notification("MediaDownload", {
                body: `All downloads finished (${ev.lastTitle})`,
              });
            };
            if (Notification.permission === "granted") {
              sendNotif();
            } else if (Notification.permission !== "denied") {
              Notification.requestPermission().then((p) => {
                if (p === "granted") sendNotif();
              });
            }
          }
          if (ev.onQueueComplete === "sleep") {
            api.triggerPowerAction("sleep").catch(() => {});
          } else if (ev.onQueueComplete === "shutdown") {
            setShutdownCountdown(60);
            api.triggerPowerAction("shutdown").catch(() => {});
          }
        }
      )
      .then((u) => unsubs.push(u));

    return () => unsubs.forEach((u) => u());
  }, [refreshBootstrap, refreshTasks]);

  const handleSaveSettings = async (next: AppSettings) => {
    try {
      if (isTauriRuntime()) {
        await api.saveSettings(next);
      }
      setBootstrap((prev) => ({ ...prev, settings: next }));
      showToast(next.language === "zh" ? "设置已保存" : "Settings saved");
    } catch (e) {
      showToast(String(e));
    }
  };

  const activeTasks = tasks.filter((x) => x.status === "running");
  const totalSpeed = activeTasks.reduce((acc, x) => acc + (x.speedBps || 0), 0);

  return (
    <div className="min-h-screen flex flex-col bg-bg text-fg">
      {/* Top Status Header */}
      <header className="h-11 px-3 border-b border-border bg-sidebar flex items-center justify-between gap-3 shrink-0 select-none">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="w-6 h-6 rounded-md bg-primary text-primary-fg flex items-center justify-center font-bold text-xs shadow-sm">
            MD
          </div>
          <span className="font-semibold text-sm tracking-tight">{t.appName}</span>
          {bootstrap.isPortable && (
            <span className="px-1.5 py-0.5 rounded text-[11px] bg-secondary text-muted border border-border">
              {t.portableBadge}
            </span>
          )}
        </div>

        <div className="flex items-center gap-2 text-xs">
          <button
            onClick={() => handleSaveSettings({ ...settings, clipboardWatch: !settings.clipboardWatch })}
            className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-card border transition cursor-pointer ${
              settings.clipboardWatch
                ? "border-primary text-primary"
                : "border-border text-muted"
            }`}
          >
            <ClipboardCheck className="w-3.5 h-3.5" />
            <span className="hidden sm:inline">
              {settings.clipboardWatch ? t.header.clipboardOn : t.header.clipboardOff}
            </span>
          </button>

          <button
            onClick={() => setPage("settings")}
            className="hidden md:inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-card border border-border hover:border-primary cursor-pointer"
          >
            <span
              className={`w-2 h-2 rounded-full ${
                settings.proxyUrl ? "bg-success" : "bg-muted"
              }`}
            />
            <span className="font-mono text-muted">
              {settings.proxyUrl || t.header.proxyUnset}
            </span>
          </button>

          <button
            onClick={() => setPage("queue")}
            className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-card border border-border hover:border-primary cursor-pointer"
          >
            <Download className="w-3.5 h-3.5 text-primary" />
            <span className="font-mono tabular-nums font-medium">{formatSpeed(totalSpeed)}</span>
          </button>
        </div>
      </header>

      <div className="flex flex-1 min-h-0 flex-col md:flex-row">
        {/* Navigation Rail */}
        <aside className="md:w-56 border-b md:border-b-0 md:border-r border-border bg-sidebar flex md:flex-col justify-between p-2 gap-1 shrink-0 overflow-x-auto">
          <nav className="flex md:flex-col gap-1 min-w-max md:min-w-0">
            {[
              { id: "x" as NavPage, label: t.nav.x, icon: <span className="font-bold text-sm w-4 text-center">𝕏</span> },
              { id: "tg" as NavPage, label: t.nav.tg, icon: <Send className="w-4 h-4" /> },
              { id: "web" as NavPage, label: t.nav.web, icon: <Globe className="w-4 h-4" /> },
              { id: "subs" as NavPage, label: t.nav.subs, icon: <RefreshCw className="w-4 h-4" /> },
              {
                id: "queue" as NavPage,
                label: t.nav.queue,
                icon: <Download className="w-4 h-4" />,
                badge: activeTasks.length,
              },
              { id: "vault" as NavPage, label: t.nav.vault, icon: <Archive className="w-4 h-4" /> },
              { id: "settings" as NavPage, label: t.nav.settings, icon: <Settings className="w-4 h-4" /> },
            ].map((item) => {
              const active = page === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => setPage(item.id)}
                  className={`flex items-center justify-between gap-2 px-3 py-2 rounded-lg text-sm transition cursor-pointer ${
                    active
                      ? "bg-primary/15 text-primary font-semibold"
                      : "text-muted hover:bg-secondary hover:text-fg"
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    {item.icon}
                    <span>{item.label}</span>
                  </span>
                  {item.badge ? (
                    <span className="px-1.5 py-0.5 text-xs rounded-full bg-primary text-primary-fg font-mono">
                      {item.badge}
                    </span>
                  ) : null}
                </button>
              );
            })}
          </nav>

          <div className="hidden md:block pt-3 border-t border-border text-xs">
            <div className="px-2.5 py-2 rounded-lg bg-card border border-border space-y-1.5">
              <div className="flex items-center justify-between">
                <span className="text-muted">X Cookie</span>
                <span className={bootstrap.hasXCookie ? "text-success font-medium" : "text-warning"}>
                  {bootstrap.hasXCookie ? "OK" : "—"}
                </span>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-muted">{t.header.archiveCount}</span>
                <span className="font-mono">{bootstrap.archiveCount}</span>
              </div>
            </div>
          </div>
        </aside>

        {/* Main Content */}
        <main className="flex-1 min-w-0 bg-content overflow-y-auto flex flex-col">
          {shutdownCountdown !== null && (
            <div className="mx-4 md:mx-5 mt-3 rounded-xl px-4 py-2.5 bg-error/15 border border-error/50 text-xs flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 font-medium text-error">
                <ShieldAlert className="w-4 h-4 shrink-0" />
                <span>
                  {settings.language === "zh"
                    ? `队列全部完成，系统将在 ${shutdownCountdown} 秒后自动关机`
                    : `All downloads complete. System will shut down in ${shutdownCountdown}s`}
                </span>
              </div>
              <button
                onClick={() => {
                  setShutdownCountdown(null);
                  api.triggerPowerAction("cancel_shutdown").catch(() => {});
                  showToast(settings.language === "zh" ? "已取消自动关机" : "Scheduled shutdown canceled");
                }}
                className="px-3 py-1 rounded-lg bg-error text-white font-semibold hover:opacity-90 cursor-pointer"
              >
                {settings.language === "zh" ? "立即取消关机" : "Cancel Shutdown"}
              </button>
            </div>
          )}

          {settings.disclaimerAccepted && missingEngines.length > 0 && !bannerDismissed && (
            <div className="mx-4 md:mx-5 mt-3 rounded-xl px-4 py-2.5 bg-primary/10 border border-primary/35 text-xs flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 min-w-0">
                <Download className="w-4 h-4 text-primary shrink-0" />
                <span className="truncate">
                  {t.engineBanner.missingPrefix}
                  <strong className="font-mono">{missingEngines.join(", ")}</strong>
                  {engineDlProgress && (
                    <span className="ml-2 font-mono text-primary">
                      ({engineDlProgress.engine}: {engineDlProgress.percent.toFixed(0)}%)
                    </span>
                  )}
                </span>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  onClick={handleInitMissingEngines}
                  disabled={initingEngines}
                  className="px-3 py-1 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 disabled:opacity-50 cursor-pointer"
                >
                  {initingEngines
                    ? engineDlProgress
                      ? `${engineDlProgress.engine} ${engineDlProgress.percent.toFixed(0)}%`
                      : t.engineBanner.initializing
                    : t.engineBanner.initAll}
                </button>
                <button
                  onClick={() => setPage("settings")}
                  className="px-2.5 py-1 rounded-lg bg-card border border-border hover:border-primary cursor-pointer"
                >
                  {t.engineBanner.goSettings}
                </button>
                <button
                  onClick={() => setBannerDismissed(true)}
                  className="text-muted hover:text-fg px-1 cursor-pointer"
                >
                  ✕
                </button>
              </div>
            </div>
          )}

          {page === "x" && (
            <XPage
              t={t}
              settings={settings}
              prefillUrl={prefill?.target === "x" ? prefill.url : undefined}
              onConsumePrefill={() => setPrefill(null)}
              onNotify={showToast}
              onNavigateQueue={() => setPage("queue")}
            />
          )}
          {page === "tg" && (
            <TelegramPage
              t={t}
              settings={settings}
              onSaveSettings={handleSaveSettings}
              prefillUrl={prefill?.target === "tg" ? prefill.url : undefined}
              onConsumePrefill={() => setPrefill(null)}
              onNotify={showToast}
              onNavigateQueue={() => setPage("queue")}
            />
          )}
          {page === "web" && (
            <WebStreamPage
              t={t}
              prefillUrl={prefill?.target === "web" ? prefill.url : undefined}
              onConsumePrefill={() => setPrefill(null)}
              onNotify={showToast}
              onNavigateQueue={() => setPage("queue")}
            />
          )}
          {page === "subs" && (
            <SubscriptionsPage
              t={t}
              onNotify={showToast}
              onNavigateQueue={() => setPage("queue")}
            />
          )}
          {page === "queue" && (
            <QueuePage t={t} tasks={tasks} onRefresh={refreshTasks} onNotify={showToast} />
          )}
          {page === "vault" && <VaultPage t={t} onNotify={showToast} />}
          {page === "settings" && (
            <SettingsPage
              t={t}
              settings={settings}
              isPortable={bootstrap.isPortable}
              dataDir={bootstrap.dataDir}
              hasXCookie={bootstrap.hasXCookie}
              hasTgApiHash={bootstrap.hasTgApiHash}
              onSaveSettings={handleSaveSettings}
              onRefreshBootstrap={refreshBootstrap}
              onEnginesChanged={refreshEngineBanner}
              onNotify={showToast}
            />
          )}
        </main>
      </div>

      {/* Clipboard Auto-Detected URL Floating Prompt */}
      {clipboardAlert && (
        <div className="fixed bottom-5 right-5 z-40 max-w-sm w-full bg-card border border-primary rounded-xl p-3.5 shadow-xl space-y-2.5">
          <div className="flex items-center justify-between text-xs">
            <span className="font-semibold text-primary">
              {t.clipboardPopup.detected} ({clipboardAlert.platform})
            </span>
            <button
              onClick={() => setClipboardAlert(null)}
              className="text-muted hover:text-fg cursor-pointer"
            >
              ✕
            </button>
          </div>
          <div className="text-xs font-mono text-muted truncate">{clipboardAlert.url}</div>
          <div className="flex justify-end gap-2 text-xs">
            <button
              onClick={() => setClipboardAlert(null)}
              className="px-2.5 py-1 rounded bg-secondary cursor-pointer"
            >
              {t.clipboardPopup.dismiss}
            </button>
            <button
              onClick={() => {
                const target: NavPage =
                  clipboardAlert.platform === "X"
                    ? "x"
                    : clipboardAlert.platform === "TG"
                    ? "tg"
                    : "web";
                setPrefill({ target, url: clipboardAlert.url });
                setPage(target);
                setClipboardAlert(null);
              }}
              className="px-3 py-1 rounded bg-primary text-primary-fg font-medium cursor-pointer"
            >
              {t.clipboardPopup.openAndInspect}
            </button>
          </div>
        </div>
      )}

      {/* First-Run Legal Disclaimer & Compliance Modal */}
      {!settings.disclaimerAccepted && (
        <div className="fixed inset-0 z-50 bg-black/60 backdrop-blur-xs flex items-center justify-center p-4">
          <div className="bg-card border border-border rounded-2xl max-w-lg w-full p-6 space-y-4 shadow-2xl">
            <div className="flex items-center gap-2.5">
              <ShieldAlert className="w-5 h-5 text-warning shrink-0" />
              <h2 className="text-base font-bold">{t.disclaimer.title}</h2>
            </div>
            <div className="space-y-2.5 text-xs text-muted leading-relaxed">
              {t.disclaimer.body.map((p, idx) => (
                <p key={idx}>{p}</p>
              ))}
            </div>
            <div className="flex items-center justify-between pt-2 border-t border-border">
              <button
                onClick={() =>
                  setBootstrap((prev) => ({
                    ...prev,
                    settings: {
                      ...prev.settings,
                      language: prev.settings.language === "zh" ? "en" : "zh",
                    },
                  }))
                }
                className="text-xs text-muted hover:text-fg underline cursor-pointer"
              >
                {settings.language === "zh" ? "Switch to English" : "切换为简体中文"}
              </button>
              <button
                onClick={() => handleSaveSettings({ ...settings, disclaimerAccepted: true })}
                className="px-4 py-2 rounded-lg bg-primary text-primary-fg text-xs font-semibold hover:opacity-90 cursor-pointer"
              >
                {t.disclaimer.accept}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Toast */}
      {toast && (
        <div className="fixed top-14 right-4 z-50 px-4 py-2.5 rounded-lg bg-card border border-primary text-xs font-medium shadow-lg max-w-sm">
          {toast}
        </div>
      )}
    </div>
  );
}

export default App;
