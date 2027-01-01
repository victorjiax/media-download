export type Lang = "zh" | "en";
export type ThemeMode = "system" | "light" | "dark";
export type NavPage = "x" | "tg" | "web" | "subs" | "queue" | "vault" | "settings";

export interface TgProxySite {
  name: string;
  urlTemplate: string;
  kind: "mirror" | "web";
  enabled: boolean;
}

export interface UpdateProxySite {
  name: string;
  baseUrl: string;
  enabled: boolean;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  tag: string;
  hasUpdate: boolean;
  publishedAt: string;
  releaseUrl: string;
  notes: string;
  assetName: string;
  downloadUrl: string;
  sha256: string;
  assetSize: number;
  isPortablePackage: boolean;
  resolvedVia: string;
}

export interface UpdateProgressPayload {
  phase: "downloading" | "verified";
  source: string;
  percent: number;
  downloaded: number;
  total: number;
}

export interface AppSettings {
  downloadDir: string;
  namingTemplate: string;
  proxyUrl: string;
  maxConcurrentDownloads: number;
  speedLimitKbps: number;
  xRequestDelayMs: number;
  tgWorkers: number;
  clipboardWatch: boolean;
  closeToTray: boolean;
  notifyOnComplete: boolean;
  onQueueComplete: "none" | "sleep" | "shutdown";
  language: Lang;
  theme: ThemeMode;
  exportMetadata: boolean;
  gifToRealGif: boolean;
  skipArchived: boolean;
  disclaimerAccepted: boolean;
  cookieMode: "file" | "browser";
  cookieBrowser: "firefox" | "chrome" | "edge";
  tgApiId: number | null;
  tgGuestProxies: TgProxySite[];
  autoCheckUpdates: boolean;
  updateProxies: UpdateProxySite[];
  customYtdlpPath: string;
  customGallerydlPath: string;
  customFfmpegPath: string;
}

export interface ArchiveEntry {
  archiveKey: string;
  platform: string;
  sourceId: string;
  mediaId: string;
  localPath: string;
  archivedAt: string;
  exists: boolean;
}

export interface AppBootstrapInfo {
  settings: AppSettings;
  appVersion: string;
  isPortable: boolean;
  dataDir: string;
  archiveCount: number;
  hasXCookie: boolean;
  xCookieHasAuthToken?: boolean;
  hasTgApiHash: boolean;
  effectiveProxy?: string;
}

export interface EngineInfo {
  name: string;
  installed: boolean;
  version: string;
  path: string;
  license: string;
  downloadUrl: string;
}

export interface EngineStatusReport {
  ytdlp: EngineInfo;
  gallerydl: EngineInfo;
  ffmpeg: EngineInfo;
  tgEngine: EngineInfo;
}

export interface XCreatorHistory {
  handle: string;
  displayName: string;
  avatarUrl: string;
  lastFetchedAt: string;
  mediaCount: number;
  subscribed: boolean;
}

export interface XMediaItem {
  id: string;
  creatorHandle: string;
  tweetId: string;
  mediaType: "image" | "video" | "gif";
  date: string;
  title: string;
  thumbUrl: string;
  mediaUrl: string;
  resolution: string;
  durationSec: number;
  sizeBytes: number;
  archived: boolean;
  metadataJson: string;
}

export interface XFetchResult {
  handle: string;
  displayName: string;
  avatarUrl: string;
  items: XMediaItem[];
  warning?: string | null;
}

export interface WebStreamFormat {
  formatId: string;
  ext: string;
  resolution: string;
  fps?: number;
  vcodec: string;
  acodec: string;
  abr?: number;
  filesize: number;
  kind: "video_only" | "audio_only" | "muxed";
  label: string;
}

export interface WebPlaylistEntry {
  index: number;
  id: string;
  title: string;
  url: string;
  durationSec: number;
  thumbnail: string;
}

export interface WebInspectResult {
  isPlaylist: boolean;
  isLive: boolean;
  site: string;
  id: string;
  title: string;
  uploader: string;
  uploadDate: string;
  durationSec: number;
  thumbnail: string;
  description: string;
  webpageUrl: string;
  videoFormats: WebStreamFormat[];
  audioFormats: WebStreamFormat[];
  subtitles: string[];
  playlistEntries: WebPlaylistEntry[];
}

export interface TgUserInfo {
  authorized: boolean;
  id?: number;
  username?: string;
  first_name?: string;
  last_name?: string;
  phone?: string;
  premium?: boolean;
}

export interface TgDialogItem {
  id: number;
  access_hash: number;
  peer_type: "channel" | "chat" | "user";
  title: string;
  username?: string;
  is_private: boolean;
  is_channel: boolean;
  is_forum: boolean;
  no_forwards: boolean;
  member_count?: number;
}

export interface TgMediaMessage {
  message_id: number;
  chat_id: number;
  access_hash: number;
  peer_type: string;
  date: number;
  media_type: "video" | "photo" | "gif" | "document" | "audio";
  file_name: string;
  mime_type?: string;
  size_bytes: number;
  duration?: number;
  width?: number;
  height?: number;
  caption?: string;
  grouped_id?: number;
  has_thumb: boolean;
  thumb_base64?: string;
}

export interface GuestPreviewResult {
  supported: boolean;
  reason: string;
  title: string;
  directVideoUrl?: string | null;
  thumbnailUrl?: string | null;
}

export interface GuestMediaItem {
  id: string;
  channel: string;
  messageId: string;
  mediaType: "video" | "photo";
  title: string;
  mediaUrl: string;
  thumbnailUrl: string;
  ext: string;
  sourceUrl: string;
}

export interface GuestFailure {
  input: string;
  channel: string;
  messageId: string;
  reason: string;
  isPrivate: boolean;
  suggestProxySites: boolean;
}

export interface GuestInspectResult {
  items: GuestMediaItem[];
  failures: GuestFailure[];
}

export interface SubscriptionRecord {
  id: string;
  platform: "X" | "TG" | "WEB";
  sourceKey: string;
  displayName: string;
  lastCursor: string;
  lastSyncAt: string;
  archivedCount: number;
  extraJson: string;
}

export interface DownloadTaskRecord {
  id: string;
  platform: "X" | "TG" | "WEB";
  engine: string;
  title: string;
  sourceUrl: string;
  outputPath: string;
  status: "queued" | "running" | "paused" | "done" | "error" | "canceled";
  progress: number;
  speedBps: number;
  sizeBytes: number;
  downloadedBytes: number;
  errorMsg: string;
  isLivestream: boolean;
  payloadJson: string;
  createdAt: string;
  updatedAt: string;
}

export interface EnqueueTaskRequest {
  platform: "X" | "TG" | "WEB";
  engine: string;
  title: string;
  author: string;
  sourceUrl: string;
  archiveKey?: string;
  mediaId: string;
  ext: string;
  isLivestream: boolean;
  payload: Record<string, unknown>;
}
