import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppBootstrapInfo,
  AppSettings,
  ArchiveEntry,
  DownloadTaskRecord,
  EngineStatusReport,
  EnqueueTaskRequest,
  GuestInspectResult,
  GuestPreviewResult,
  SubscriptionRecord,
  TgDialogItem,
  TgMediaMessage,
  TgUserInfo,
  UpdateCheckResult,
  WebInspectResult,
  XCreatorHistory,
  XFetchResult,
  XMediaItem,
} from "../types";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/** Routes remote X/Web/TG thumbnail URLs through the Rust mvproxy custom protocol so system/in-app proxies always apply.
 *  Uses `http://mvproxy.localhost` on Windows WebView2 and `mvproxy://localhost` on macOS/Linux WKWebView. */
function mvProxyBase(): string {
  const isWin = typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
  return isWin ? "http://mvproxy.localhost" : "mvproxy://localhost";
}

export function proxyThumbUrl(rawUrl: string): string {
  if (!rawUrl) return "";
  if (rawUrl.startsWith("data:")) return rawUrl;
  if (!isTauriRuntime()) return rawUrl;
  return `${mvProxyBase()}/thumb?url=${encodeURIComponent(rawUrl)}`;
}

/** Routes remote X/Web video/GIF preview URLs through Rust mvproxy Range forwarding so proxy & Referer apply. */
export function proxyMediaUrl(rawUrl: string): string {
  if (!rawUrl) return "";
  if (!isTauriRuntime()) return rawUrl;
  return `${mvProxyBase()}/media?media=${encodeURIComponent(rawUrl)}`;
}

/** Serves a verified SQLite-archived local media file for Vault thumbnails & Lightbox playback. */
export function localMediaUrl(localPath: string): string {
  if (!localPath || !isTauriRuntime()) return "";
  return `${mvProxyBase()}/local?local=${encodeURIComponent(localPath)}`;
}

export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "—";
  const units = ["B", "KB", "MB", "GB"];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val.toFixed(idx >= 2 ? 1 : 0)} ${units[idx]}`;
}

export function formatSpeed(bps: number): string {
  if (!bps || bps <= 0) return "0 B/s";
  return `${formatBytes(bps)}/s`;
}

export function formatEta(remainingBytes: number, speedBps: number): string {
  if (!speedBps || speedBps <= 0 || !remainingBytes || remainingBytes <= 0) return "";
  const secs = Math.ceil(remainingBytes / speedBps);
  if (secs > 86400) return ">1d";
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

export function formatDuration(sec?: number): string {
  if (!sec || sec <= 0) return "";
  const total = Math.round(sec);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

export const api = {
  getBootstrapInfo: () => invoke<AppBootstrapInfo>("get_bootstrap_info"),
  saveSettings: (settings: AppSettings) => invoke<void>("save_settings", { settings }),
  saveXCookiesText: (content: string) => invoke<string>("save_x_cookies_text", { content }),
  saveXTokens: (authToken: string, ct0: string) => invoke<void>("save_x_tokens", { authToken, ct0 }),
  clearXCookies: () => invoke<void>("clear_x_cookies"),
  saveTgApiCredentials: (apiId: number, apiHash: string) =>
    invoke<void>("save_tg_api_credentials", { apiId, apiHash }),
  launchBrowserLogin: (browser: string, url: string) =>
    invoke<string>("launch_browser_login", { browser, url }),
  testBrowserCookies: (browser: string) => invoke<string>("test_browser_cookies", { browser }),
  updatePortableConfigDir: (newDir: string) =>
    invoke<string>("update_portable_config_dir", { newDir }),
  openLocalFile: (path: string) => invoke<void>("open_local_file", { path }),
  revealLocalFile: (path: string) => invoke<void>("reveal_local_file", { path }),

  getEngineStatus: () => invoke<EngineStatusReport>("get_engine_status"),
  installEngine: (engineName: string) => invoke<string>("install_engine", { engineName }),
  testProxy: (proxyUrl: string) => invoke<number>("test_proxy", { proxyUrl }),

  fetchXMedia: (req: {
    input: string;
    dateStart?: string;
    dateEnd?: string;
    includeRetweets: boolean;
    includeQuotes?: boolean;
    deepSearchMode: boolean;
    maxItems: number;
  }) => invoke<XFetchResult>("fetch_x_media", { req }),
  cancelXFetch: () => invoke<void>("cancel_x_fetch"),
  listXCreators: () => invoke<XCreatorHistory[]>("list_x_creators"),
  listXMediaCache: (handle?: string) => invoke<XMediaItem[]>("list_x_media_cache", { handle }),
  removeXCreator: (handle: string) => invoke<void>("remove_x_creator", { handle }),
  clearAllXCreators: () => invoke<void>("clear_all_x_creators"),
  clearXMediaCache: (handle?: string) => invoke<void>("clear_x_media_cache", { handle }),

  inspectWebUrl: (req: {
    url: string;
    useCookies: boolean;
    referer?: string;
    userAgent?: string;
    customHeaders?: Record<string, string>;
  }) => invoke<WebInspectResult>("inspect_web_url", { req }),
  cancelWebInspect: () => invoke<void>("cancel_web_inspect"),

  tgAuthStatus: () => invoke<TgUserInfo>("tg_auth_status"),
  tgStartQrLogin: () => invoke<unknown>("tg_start_qr_login"),
  tgStartPhoneLogin: (phone: string) => invoke<unknown>("tg_start_phone_login", { phone }),
  tgVerifyCode: (code: string) =>
    invoke<{ need_password: boolean; user?: TgUserInfo }>("tg_verify_code", { code }),
  tgVerifyPassword: (password: string) => invoke<TgUserInfo>("tg_verify_password", { password }),
  tgLogout: () => invoke<unknown>("tg_logout"),
  tgListDialogs: (limit = 300) => invoke<TgDialogItem[]>("tg_list_dialogs", { limit }),
  tgListMessages: (req: {
    peerType: string;
    chatId: number;
    accessHash: number;
    offsetId: number;
    limit: number;
    mediaFilter: string;
    query: string;
  }) => invoke<{ items: TgMediaMessage[]; next_offset: number }>("tg_list_messages", { req }),
  tgResolveLinks: (links: string[], expandAlbums: boolean) =>
    invoke<TgMediaMessage[]>("tg_resolve_links", { links, expandAlbums }),
  tgGuestPreview: (url: string) => invoke<GuestPreviewResult>("tg_guest_preview", { url }),
  tgGuestInspect: (inputs: string[]) => invoke<GuestInspectResult>("tg_guest_inspect", { inputs }),

  enqueueDownloads: (requests: EnqueueTaskRequest[]) =>
    invoke<DownloadTaskRecord[]>("enqueue_downloads", { requests }),
  listDownloadTasks: () => invoke<DownloadTaskRecord[]>("list_download_tasks"),
  pauseDownloadTask: (taskId: string) => invoke<void>("pause_download_task", { taskId }),
  stopLivestreamTask: (taskId: string) => invoke<void>("stop_livestream_task", { taskId }),
  cancelDownloadTask: (taskId: string) => invoke<void>("cancel_download_task", { taskId }),
  resumeDownloadTask: (taskId: string) => invoke<void>("resume_download_task", { taskId }),
  deleteDownloadTask: (taskId: string) => invoke<void>("delete_download_task", { taskId }),
  clearCompletedTasks: () => invoke<void>("clear_completed_tasks"),

  listSubscriptions: () => invoke<SubscriptionRecord[]>("list_subscriptions"),
  addSubscription: (platform: string, sourceKey: string, displayName: string, extraJson?: string) =>
    invoke<SubscriptionRecord>("add_subscription", { platform, sourceKey, displayName, extraJson }),
  deleteSubscription: (id: string) => invoke<void>("delete_subscription", { id }),
  syncSubscription: (id: string) => invoke<number>("sync_subscription", { id }),

  listArchivedMedia: (platform?: string, query?: string) =>
    invoke<ArchiveEntry[]>("list_archived_media", { platform, query }),
  deleteArchivedEntry: (archiveKey: string, deleteFile: boolean) =>
    invoke<void>("delete_archived_entry", { archiveKey, deleteFile }),
  pruneMissingArchivedMedia: () => invoke<number>("prune_missing_archived_media"),
  triggerPowerAction: (action: string) => invoke<void>("trigger_power_action", { action }),
  checkAppUpdate: () => invoke<UpdateCheckResult>("check_app_update"),
  downloadAndApplyUpdate: (info: UpdateCheckResult) =>
    invoke<string>("download_and_apply_update", { info }),
  openUpdateLog: () => invoke<string>("open_update_log"),

  exportSanitizedLogs: () => invoke<string>("export_sanitized_logs"),

  listenEvent: <T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> =>
    listen<T>(event, (e) => handler(e.payload)),
};
