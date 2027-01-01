import { useEffect, useMemo, useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  ArrowUpCircle,
  CheckCircle2,
  Download,
  ExternalLink,
  FileText,
  FolderCog,
  FolderOpen,
  Globe,
  KeyRound,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Trash2,
  Upload,
} from "lucide-react";
import { DEFAULT_TG_GUEST_PROXIES, DEFAULT_UPDATE_PROXIES } from "../App";
import type { Dict } from "../i18n";
import { api, isTauriRuntime } from "../lib/api";
import type {
  AppSettings,
  EngineStatusReport,
  Lang,
  TgProxySite,
  ThemeMode,
  UpdateCheckResult,
  UpdateProxySite,
} from "../types";

interface Props {
  t: Dict;
  settings: AppSettings;
  appVersion: string;
  isPortable: boolean;
  dataDir: string;
  hasXCookie: boolean;
  xCookieHasAuthToken: boolean;
  hasTgApiHash: boolean;
  availableUpdate: UpdateCheckResult | null;
  checkingUpdate: boolean;
  onCheckUpdateNow: () => Promise<UpdateCheckResult | null>;
  onOpenUpdateModal: () => void;
  onSaveSettings: (s: AppSettings) => Promise<void>;
  onRefreshBootstrap: () => Promise<void>;
  onEnginesChanged?: () => void;
  onUnsavedChange?: (dirty: boolean) => void;
  onNotify: (msg: string) => void;
}

export function SettingsPage({
  t,
  settings,
  appVersion,
  isPortable,
  dataDir,
  hasXCookie,
  xCookieHasAuthToken,
  hasTgApiHash,
  availableUpdate,
  checkingUpdate,
  onCheckUpdateNow,
  onOpenUpdateModal,
  onSaveSettings,
  onRefreshBootstrap,
  onEnginesChanged,
  onUnsavedChange,
  onNotify,
}: Props) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [cookieTab, setCookieTab] = useState<"browser" | "file" | "token">(
    hasXCookie ? "file" : "browser"
  );
  const [authToken, setAuthToken] = useState("");
  const [ct0, setCt0] = useState("");
  const [testingCookie, setTestingCookie] = useState(false);
  const [cookieTestResult, setCookieTestResult] = useState<{ ok: boolean; msg: string } | null>(null);

  const [tgApiId, setTgApiId] = useState(settings.tgApiId ? String(settings.tgApiId) : "");
  const [tgApiHash, setTgApiHash] = useState("");

  // TG guest proxy site add form
  const [newProxyName, setNewProxyName] = useState("");
  const [newProxyUrl, setNewProxyUrl] = useState("");
  const [newProxyKind, setNewProxyKind] = useState<"web" | "mirror">("web");

  // GitHub update acceleration proxy add form
  const [newUpdProxyName, setNewUpdProxyName] = useState("");
  const [newUpdProxyUrl, setNewUpdProxyUrl] = useState("");
  const [lastUpdateCheck, setLastUpdateCheck] = useState<UpdateCheckResult | null>(null);

  const [engines, setEngines] = useState<EngineStatusReport | null>(null);
  const [installingEngine, setInstallingEngine] = useState<string | null>(null);
  const [engineProgress, setEngineProgress] = useState<{ engine: string; percent: number } | null>(null);
  const [dragActive, setDragActive] = useState(false);

  useEffect(() => {
    setDraft(settings);
    setTgApiId(settings.tgApiId ? String(settings.tgApiId) : "");
  }, [settings]);

  const hasUnsavedChanges = useMemo(
    () => JSON.stringify(draft) !== JSON.stringify(settings),
    [draft, settings]
  );

  useEffect(() => {
    onUnsavedChange?.(hasUnsavedChanges);
    return () => onUnsavedChange?.(false);
  }, [hasUnsavedChanges, onUnsavedChange]);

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

  const persistPatch = async (patch: Partial<AppSettings>) => {
    const next = { ...draft, ...patch };
    setDraft(next);
    await onSaveSettings(next);
  };

  // Switching tabs only changes the active input form; it NEVER overwrites or invalidates saved cookies.
  const handleSelectCookieTab = (tab: "browser" | "file" | "token") => {
    setCookieTab(tab);
    setCookieTestResult(null);
  };

  const handleLaunchBrowserLogin = async () => {
    if (!isTauriRuntime()) return;
    try {
      const msg = await api.launchBrowserLogin(draft.cookieBrowser, "https://x.com/login");
      onNotify(msg);
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleTestBrowserCookie = async () => {
    if (!isTauriRuntime()) return;
    setTestingCookie(true);
    setCookieTestResult(null);
    try {
      const msg = await api.testBrowserCookies(draft.cookieBrowser);
      setCookieTestResult({ ok: true, msg });
      await onRefreshBootstrap();
      onNotify(msg);
    } catch (e) {
      setCookieTestResult({ ok: false, msg: String(e) });
    } finally {
      setTestingCookie(false);
    }
  };

  const handleClearSavedCookies = async () => {
    if (!isTauriRuntime()) return;
    try {
      await api.clearXCookies();
      setCookieTestResult(null);
      await onRefreshBootstrap();
      onNotify(t.settings.clearCookies);
    } catch (e) {
      onNotify(String(e));
    }
  };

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

  const handleChangePortableConfigDir = async () => {
    if (!isTauriRuntime() || !isPortable) return;
    try {
      const selected = await openFileDialog({
        directory: true,
        multiple: false,
        defaultPath: dataDir || undefined,
      });
      if (typeof selected === "string" && selected) {
        await api.updatePortableConfigDir(selected);
        await onRefreshBootstrap();
        onNotify(t.settings.configDirMigratedRestart);
      }
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleFileInputCookies = async (file: File | null) => {
    if (!file) return;
    try {
      const text = await file.text();
      const msg = await api.saveXCookiesText(text);
      if (draft.cookieMode !== "file") {
        await persistPatch({ cookieMode: "file" });
      }
      await onRefreshBootstrap();
      onNotify(msg || "cookies.txt encrypted & saved (DPAPI)");
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleAddTgProxy = async () => {
    const name = newProxyName.trim();
    const urlTemplate = newProxyUrl.trim();
    if (!name || !urlTemplate) return;
    if (!(urlTemplate.startsWith("http://") || urlTemplate.startsWith("https://"))) {
      onNotify("URL must start with http:// or https://");
      return;
    }
    const nextList: TgProxySite[] = [
      ...(draft.tgGuestProxies || []),
      { name, urlTemplate, kind: newProxyKind, enabled: true },
    ];
    setNewProxyName("");
    setNewProxyUrl("");
    await persistPatch({ tgGuestProxies: nextList });
  };

  const handleToggleTgProxy = async (idx: number) => {
    const nextList = (draft.tgGuestProxies || []).map((item, i) =>
      i === idx ? { ...item, enabled: !item.enabled } : item
    );
    await persistPatch({ tgGuestProxies: nextList });
  };

  const handleDeleteTgProxy = async (idx: number) => {
    const nextList = (draft.tgGuestProxies || []).filter((_, i) => i !== idx);
    await persistPatch({ tgGuestProxies: nextList });
  };

  const handleResetTgProxies = async () => {
    await persistPatch({ tgGuestProxies: DEFAULT_TG_GUEST_PROXIES });
  };

  const handleAddUpdateProxy = async () => {
    const name = newUpdProxyName.trim();
    const baseUrl = newUpdProxyUrl.trim();
    if (!name || !baseUrl) return;
    if (!(baseUrl.startsWith("http://") || baseUrl.startsWith("https://"))) {
      onNotify("URL must start with http:// or https://");
      return;
    }
    const nextList: UpdateProxySite[] = [
      ...(draft.updateProxies || []),
      { name, baseUrl, enabled: true },
    ];
    setNewUpdProxyName("");
    setNewUpdProxyUrl("");
    await persistPatch({ updateProxies: nextList });
  };

  const handleToggleUpdateProxy = async (idx: number) => {
    const nextList = (draft.updateProxies || []).map((item, i) =>
      i === idx ? { ...item, enabled: !item.enabled } : item
    );
    await persistPatch({ updateProxies: nextList });
  };

  const handleDeleteUpdateProxy = async (idx: number) => {
    const nextList = (draft.updateProxies || []).filter((_, i) => i !== idx);
    await persistPatch({ updateProxies: nextList });
  };

  const handleResetUpdateProxies = async () => {
    await persistPatch({ updateProxies: DEFAULT_UPDATE_PROXIES });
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

  const handleUpdateAllEngines = async () => {
    if (!isTauriRuntime() || installingEngine !== null) return;
    const targets = ["yt-dlp", "gallery-dl", "ffmpeg"];
    const ok: string[] = [];
    const failed: string[] = [];
    for (const name of targets) {
      setInstallingEngine(name);
      try {
        await api.installEngine(name);
        ok.push(name);
      } catch (e) {
        failed.push(`${name}: ${String(e).slice(0, 60)}`);
      }
    }
    setInstallingEngine(null);
    setEngineProgress(null);
    await loadEngines();
    if (failed.length === 0) {
      onNotify(`${t.settings.updateAllEngines}: ${ok.join(", ")}`);
    } else {
      onNotify(`OK (${ok.join(", ") || "0"}) · Failed: ${failed[0]}`);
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

  const proxySites = draft.tgGuestProxies || [];

  return (
    <div className="p-4 md:p-5 space-y-4 max-w-5xl pb-24">
      {/* Row 1: 3-Tab Cookie Auth & Telegram API Credentials */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="bg-card border border-border rounded-xl p-4 space-y-3">
          <div className="flex items-center justify-between gap-2">
            <h3 className="font-semibold text-sm">{t.settings.cookieTitle}</h3>
            <span
              className={`px-2 py-0.5 rounded-full text-xs font-medium ${
                hasXCookie && xCookieHasAuthToken
                  ? "bg-success/15 text-success"
                  : "bg-warning/15 text-warning"
              }`}
            >
              {hasXCookie && xCookieHasAuthToken
                ? t.settings.installed
                : hasXCookie
                ? "Web Only"
                : t.settings.missing}
            </span>
          </div>

          {hasXCookie && (
            <div
              className={`flex flex-wrap items-center justify-between gap-2 px-2.5 py-2 rounded-lg border text-xs ${
                xCookieHasAuthToken
                  ? "bg-success/10 border-success/30 text-success"
                  : "bg-warning/10 border-warning/30 text-warning"
              }`}
            >
              <div className="flex items-center gap-1.5 min-w-0 flex-1">
                {xCookieHasAuthToken ? (
                  <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                ) : (
                  <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                )}
                <span className="leading-snug">
                  {xCookieHasAuthToken ? t.settings.cookieSavedAuth : t.settings.cookieSavedNoAuth}
                </span>
              </div>
              <button
                onClick={handleClearSavedCookies}
                className="px-2 py-1 rounded bg-bg/80 border border-border text-muted hover:text-error hover:border-error text-[11px] cursor-pointer shrink-0"
              >
                {t.settings.clearCookies}
              </button>
            </div>
          )}

          {/* 3-Tab Switcher */}
          <div className="inline-flex w-full rounded-lg bg-bg p-1 border border-border text-xs">
            <button
              onClick={() => handleSelectCookieTab("browser")}
              className={`flex-1 py-1.5 px-2 rounded-md cursor-pointer transition ${
                cookieTab === "browser"
                  ? "bg-primary text-primary-fg font-semibold"
                  : "text-muted hover:text-fg"
              }`}
            >
              {t.settings.cookieTabBrowser}
            </button>
            <button
              onClick={() => handleSelectCookieTab("file")}
              className={`flex-1 py-1.5 px-2 rounded-md cursor-pointer transition ${
                cookieTab === "file"
                  ? "bg-primary text-primary-fg font-semibold"
                  : "text-muted hover:text-fg"
              }`}
            >
              {t.settings.cookieTabFile}
            </button>
            <button
              onClick={() => handleSelectCookieTab("token")}
              className={`flex-1 py-1.5 px-2 rounded-md cursor-pointer transition ${
                cookieTab === "token"
                  ? "bg-primary text-primary-fg font-semibold"
                  : "text-muted hover:text-fg"
              }`}
            >
              {t.settings.cookieTabToken}
            </button>
          </div>

          {cookieTab === "browser" && (
            <div className="space-y-3 text-xs">
              <p className="text-muted leading-relaxed">{t.settings.cookieAbeNote}</p>
              <div className="flex items-center gap-2">
                <span className="text-muted shrink-0">{t.settings.cookieModeBrowser}:</span>
                <select
                  value={draft.cookieBrowser}
                  onChange={(e) =>
                    persistPatch({
                      cookieBrowser: e.target.value as "firefox" | "chrome" | "edge",
                    })
                  }
                  className="flex-1 px-2.5 py-1.5 rounded-lg bg-bg border border-border text-xs"
                >
                  <option value="firefox">Firefox (Recommended)</option>
                  <option value="chrome">Google Chrome</option>
                  <option value="edge">Microsoft Edge</option>
                </select>
              </div>
              <div className="flex flex-wrap gap-2">
                <button
                  onClick={handleLaunchBrowserLogin}
                  className="px-3 py-2 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 cursor-pointer flex items-center gap-1.5"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  <span>{t.settings.launchBrowserLogin}</span>
                </button>
                <button
                  onClick={handleTestBrowserCookie}
                  disabled={testingCookie}
                  className="px-3 py-2 rounded-lg bg-secondary border border-border hover:border-primary font-medium disabled:opacity-50 cursor-pointer flex items-center gap-1.5"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${testingCookie ? "animate-spin" : ""}`} />
                  <span>{testingCookie ? t.settings.testingCookie : t.settings.testBrowserCookie}</span>
                </button>
              </div>
              {cookieTestResult && (
                <div
                  className={`p-2.5 rounded-lg border text-xs space-y-1.5 ${
                    cookieTestResult.ok
                      ? "bg-success/10 border-success/40 text-success"
                      : "bg-warning/10 border-warning/40 text-warning"
                  }`}
                >
                  <div className="flex items-start gap-1.5">
                    {cookieTestResult.ok ? (
                      <CheckCircle2 className="w-4 h-4 shrink-0 mt-0.5" />
                    ) : (
                      <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" />
                    )}
                    <span className="leading-relaxed">{cookieTestResult.msg}</span>
                  </div>
                  {!cookieTestResult.ok && (
                    <button
                      onClick={() => handleSelectCookieTab("token")}
                      className="underline font-medium cursor-pointer"
                    >
                      {t.settings.switchToFileOrToken} →
                    </button>
                  )}
                </div>
              )}
            </div>
          )}

          {cookieTab === "file" && (
            <div className="space-y-2.5 text-xs">
              <p className="text-muted leading-relaxed">{t.settings.cookieAbeNote}</p>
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
                className={`flex flex-col items-center justify-center gap-1.5 p-5 rounded-xl border border-dashed text-xs cursor-pointer transition ${
                  dragActive
                    ? "border-primary bg-primary/10 text-primary"
                    : "border-border bg-bg/60 text-muted hover:border-primary hover:text-fg"
                }`}
              >
                <Upload className="w-5 h-5 text-primary" />
                <span>{t.settings.importCookiesBtn}</span>
                <input
                  type="file"
                  accept=".txt"
                  className="hidden"
                  onChange={(e) => {
                    handleFileInputCookies(e.target.files?.[0] || null);
                    e.target.value = "";
                  }}
                />
              </label>
            </div>
          )}

          {cookieTab === "token" && (
            <div className="space-y-2.5 text-xs">
              <div className="text-muted flex items-center gap-1.5">
                <KeyRound className="w-3.5 h-3.5 text-primary shrink-0" />
                <span>{t.settings.xTokenTitle}</span>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                <input
                  type="password"
                  value={authToken}
                  onChange={(e) => setAuthToken(e.target.value)}
                  placeholder="auth_token"
                  className="px-2.5 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
                />
                <input
                  type="password"
                  value={ct0}
                  onChange={(e) => setCt0(e.target.value)}
                  placeholder="ct0"
                  className="px-2.5 py-2 rounded-lg bg-bg border border-border font-mono text-xs"
                />
              </div>
              <button
                onClick={async () => {
                  try {
                    await api.saveXTokens(authToken, ct0);
                    setAuthToken("");
                    setCt0("");
                    if (draft.cookieMode !== "file") {
                      await persistPatch({ cookieMode: "file" });
                    }
                    await onRefreshBootstrap();
                    onNotify("X auth_token + ct0 saved (DPAPI)");
                  } catch (e) {
                    onNotify(String(e));
                  }
                }}
                className="px-3.5 py-2 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 cursor-pointer"
              >
                {t.settings.saveTokens}
              </button>
            </div>
          )}
        </div>

        {/* Telegram API Credentials (Optional) & Network Proxy */}
        <div className="bg-card border border-border rounded-xl p-4 space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="font-semibold text-sm">{t.settings.tgCredTitle}</h3>
            <span
              className={`px-2 py-0.5 rounded-full text-xs font-medium ${
                settings.tgApiId && hasTgApiHash
                  ? "bg-success/15 text-success"
                  : "bg-secondary text-muted"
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
                    if (draft.proxyUrl !== settings.proxyUrl) {
                      await onSaveSettings(draft);
                    }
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

      {/* Row 1.5: Telegram Guest Fallback Proxy / Parser Websites */}
      <div className="bg-card border border-border rounded-xl p-4 space-y-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex-1 min-w-[260px]">
            <h3 className="font-semibold text-sm flex items-center gap-2">
              <Globe className="w-4 h-4 text-primary" />
              <span>{t.settings.tgProxyTitle}</span>
            </h3>
            <p className="text-xs text-muted mt-0.5 leading-relaxed">{t.settings.tgProxyNote}</p>
          </div>
          <button
            onClick={handleResetTgProxies}
            className="px-2.5 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-xs cursor-pointer flex items-center gap-1 shrink-0"
          >
            <RotateCcw className="w-3.5 h-3.5" />
            <span>{t.settings.tgProxyReset}</span>
          </button>
        </div>

        <div className="space-y-2 text-xs">
          {proxySites.map((site, idx) => (
            <div
              key={`${site.name}-${idx}`}
              className="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded-lg bg-bg border border-border"
            >
              <label className="flex items-center gap-2.5 min-w-0 flex-1 cursor-pointer">
                <input
                  type="checkbox"
                  checked={site.enabled}
                  onChange={() => handleToggleTgProxy(idx)}
                  className="accent-primary shrink-0"
                />
                <span className="font-medium shrink-0">{site.name}</span>
                <span className="px-1.5 py-0.5 rounded text-[10px] bg-secondary border border-border text-muted shrink-0">
                  {site.kind === "mirror" ? t.settings.tgProxyKindMirror : t.settings.tgProxyKindWeb}
                </span>
                <span className="font-mono text-[11px] text-muted truncate">{site.urlTemplate}</span>
              </label>
              <button
                onClick={() => handleDeleteTgProxy(idx)}
                className="p-1.5 rounded bg-secondary border border-border hover:border-error text-muted hover:text-error cursor-pointer shrink-0"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          ))}
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-12 gap-2 pt-1 text-xs">
          <input
            value={newProxyName}
            onChange={(e) => setNewProxyName(e.target.value)}
            placeholder={t.settings.tgProxyNamePh}
            className="sm:col-span-3 px-2.5 py-1.5 rounded-lg bg-bg border border-border text-xs"
          />
          <input
            value={newProxyUrl}
            onChange={(e) => setNewProxyUrl(e.target.value)}
            placeholder={t.settings.tgProxyUrlPh}
            className="sm:col-span-5 px-2.5 py-1.5 rounded-lg bg-bg border border-border font-mono text-xs"
          />
          <select
            value={newProxyKind}
            onChange={(e) => setNewProxyKind(e.target.value as "web" | "mirror")}
            className="sm:col-span-2 px-2 py-1.5 rounded-lg bg-bg border border-border text-xs"
          >
            <option value="web">{t.settings.tgProxyKindWeb}</option>
            <option value="mirror">{t.settings.tgProxyKindMirror}</option>
          </select>
          <button
            onClick={handleAddTgProxy}
            className="sm:col-span-2 px-3 py-1.5 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 cursor-pointer flex items-center justify-center gap-1"
          >
            <Plus className="w-3.5 h-3.5" />
            <span>{t.settings.tgProxyAdd}</span>
          </button>
        </div>
      </div>

      {/* Row 2: Storage, Portable Config Dir, Naming, Language, Theme & Tray */}
      <div className="bg-card border border-border rounded-xl p-4 space-y-4">
        <h3 className="font-semibold text-sm">{t.settings.storageTitle}</h3>

        {/* Local Config Directory (Portable-aware with one-click migrate) */}
        <div className="p-3 rounded-lg bg-bg border border-border space-y-1.5 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <FolderCog className="w-4 h-4 text-primary shrink-0" />
              <span className="font-medium">{t.settings.configDir}</span>
              {isPortable && (
                <span className="px-1.5 py-0.5 rounded bg-primary/15 text-primary text-[10px] font-semibold">
                  {t.portableBadge}
                </span>
              )}
            </div>
            <div className="flex items-center gap-1.5">
              <button
                onClick={() => dataDir && api.openLocalFile(dataDir).catch((e) => onNotify(String(e)))}
                className="px-2.5 py-1 rounded-md bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>{t.settings.openConfigDir}</span>
              </button>
              {isPortable && (
                <button
                  onClick={handleChangePortableConfigDir}
                  className="px-2.5 py-1 rounded-md bg-primary text-primary-fg font-medium hover:opacity-90 cursor-pointer"
                >
                  {t.settings.changeConfigDir}
                </button>
              )}
            </div>
          </div>
          <div className="font-mono text-[11px] text-muted break-all">{dataDir || "—"}</div>
          {isPortable && (
            <div className="text-[11px] text-muted">{t.settings.configDirPortableHint}</div>
          )}
        </div>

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
              onChange={(e) => persistPatch({ language: e.target.value as Lang })}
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
              onChange={(e) => persistPatch({ theme: e.target.value as ThemeMode })}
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

      {/* Row 3: External Engine Manager */}
      <div className="bg-card border border-border rounded-xl p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="font-semibold text-sm">{t.settings.engineTitle}</h3>
            <p className="text-xs text-muted mt-0.5">{t.settings.engineNote}</p>
          </div>
          <div className="flex items-center gap-2">
            <button
              onClick={handleUpdateAllEngines}
              disabled={installingEngine !== null}
              className="px-3 py-1.5 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 disabled:opacity-50 text-xs cursor-pointer flex items-center gap-1.5"
            >
              <Download className="w-3.5 h-3.5" />
              <span>
                {installingEngine
                  ? engineProgress
                    ? `${engineProgress.engine} ${engineProgress.percent.toFixed(0)}%`
                    : `${installingEngine}...`
                  : t.settings.updateAllEngines}
              </span>
            </button>
            <button
              onClick={loadEngines}
              className="px-3 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-xs cursor-pointer flex items-center gap-1.5"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              <span>{t.settings.refreshEngines}</span>
            </button>
          </div>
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

      {/* Row 3.5: Software Auto-Updater & GitHub Proxy Mirrors */}
      <div className="bg-card border border-border rounded-xl p-4 space-y-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex-1 min-w-[260px]">
            <h3 className="font-semibold text-sm flex items-center gap-2">
              <ArrowUpCircle className="w-4 h-4 text-primary" />
              <span>{t.updater.title}</span>
              <span className="px-2 py-0.5 rounded-full text-[11px] font-mono bg-secondary text-muted border border-border">
                v{appVersion}
              </span>
            </h3>
            <p className="text-xs text-muted mt-1 leading-relaxed">{t.updater.subtitle}</p>
          </div>
          <div className="flex items-center gap-2 shrink-0 text-xs">
            {availableUpdate?.hasUpdate && (
              <button
                onClick={onOpenUpdateModal}
                className="px-3 py-1.5 rounded-lg bg-primary text-primary-fg font-semibold hover:opacity-90 cursor-pointer flex items-center gap-1"
              >
                <Download className="w-3.5 h-3.5" />
                <span>
                  {t.updater.newVersionBadge} {availableUpdate.tag}
                </span>
              </button>
            )}
            <button
              onClick={() => api.openUpdateLog().catch((e) => onNotify(String(e)))}
              className="px-2.5 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-muted hover:text-fg cursor-pointer flex items-center gap-1"
            >
              <FileText className="w-3.5 h-3.5" />
              <span>{t.updater.openUpdateLog}</span>
            </button>
            <button
              onClick={async () => {
                const res = await onCheckUpdateNow();
                if (res) setLastUpdateCheck(res);
              }}
              disabled={checkingUpdate}
              className="px-3 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary font-medium disabled:opacity-50 cursor-pointer flex items-center gap-1.5"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${checkingUpdate ? "animate-spin" : ""}`} />
              <span>{checkingUpdate ? t.updater.checking : t.updater.checkNow}</span>
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <label className="inline-flex items-center gap-2 text-muted cursor-pointer">
            <input
              type="checkbox"
              checked={draft.autoCheckUpdates}
              onChange={(e) => persistPatch({ autoCheckUpdates: e.target.checked })}
              className="accent-primary"
            />
            <span>{t.updater.autoCheckOnStartup}</span>
          </label>
          {lastUpdateCheck && (
            <span
              className={`font-mono text-[11px] ${
                lastUpdateCheck.hasUpdate ? "text-primary font-semibold" : "text-success"
              }`}
            >
              {lastUpdateCheck.hasUpdate
                ? `${t.updater.newVersionFound}: ${lastUpdateCheck.tag} (${lastUpdateCheck.resolvedVia})`
                : `${t.updater.upToDate} · v${lastUpdateCheck.currentVersion} (${lastUpdateCheck.resolvedVia})`}
            </span>
          )}
        </div>

        <div className="pt-2 border-t border-border space-y-2 text-xs">
          <div className="flex items-center justify-between gap-2">
            <span className="font-medium text-muted">{t.updater.proxyListTitle}</span>
            <button
              onClick={handleResetUpdateProxies}
              className="px-2 py-1 rounded-md bg-secondary border border-border hover:border-primary text-[11px] cursor-pointer flex items-center gap-1"
            >
              <RotateCcw className="w-3 h-3" />
              <span>{t.updater.resetProxies}</span>
            </button>
          </div>

          <div className="space-y-1.5">
            {(draft.updateProxies || []).map((site, idx) => (
              <div
                key={`${site.name}-${idx}`}
                className="flex flex-wrap items-center justify-between gap-2 p-2 rounded-lg bg-bg border border-border"
              >
                <label className="flex items-center gap-2.5 min-w-0 flex-1 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={site.enabled}
                    onChange={() => handleToggleUpdateProxy(idx)}
                    className="accent-primary shrink-0"
                  />
                  <span className="font-medium shrink-0">{site.name}</span>
                  <span className="font-mono text-[11px] text-muted truncate">{site.baseUrl}</span>
                </label>
                <button
                  onClick={() => handleDeleteUpdateProxy(idx)}
                  className="p-1 rounded bg-secondary border border-border hover:border-error text-muted hover:text-error cursor-pointer shrink-0"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-12 gap-2 pt-1">
            <input
              value={newUpdProxyName}
              onChange={(e) => setNewUpdProxyName(e.target.value)}
              placeholder={t.updater.proxyNamePh}
              className="sm:col-span-4 px-2.5 py-1.5 rounded-lg bg-bg border border-border text-xs"
            />
            <input
              value={newUpdProxyUrl}
              onChange={(e) => setNewUpdProxyUrl(e.target.value)}
              placeholder={t.updater.proxyUrlPh}
              className="sm:col-span-6 px-2.5 py-1.5 rounded-lg bg-bg border border-border font-mono text-xs"
            />
            <button
              onClick={handleAddUpdateProxy}
              className="sm:col-span-2 px-3 py-1.5 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 cursor-pointer flex items-center justify-center gap-1"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>{t.updater.addProxy}</span>
            </button>
          </div>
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

      {/* Sticky Unsaved Changes Bar */}
      {hasUnsavedChanges && (
        <div className="fixed bottom-4 left-1/2 -translate-x-1/2 z-30 bg-card border border-primary rounded-xl px-4 py-2.5 shadow-xl flex items-center gap-3 text-xs">
          <span className="font-medium text-fg">{t.settings.unsavedHint}</span>
          <button
            onClick={() => setDraft(settings)}
            className="px-2.5 py-1 rounded-md bg-secondary border border-border hover:border-primary cursor-pointer"
          >
            {t.settings.discardChanges}
          </button>
          <button
            onClick={() => onSaveSettings(draft)}
            className="px-3 py-1 rounded-md bg-primary text-primary-fg font-semibold hover:opacity-90 cursor-pointer"
          >
            {t.settings.saveAll}
          </button>
        </div>
      )}
    </div>
  );
}
