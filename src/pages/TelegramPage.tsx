import { useEffect, useRef, useState } from "react";
import QRCode from "qrcode";
import {
  AlertTriangle,
  Download,
  ExternalLink,
  Film,
  Globe,
  Image as ImageIcon,
  LayoutGrid,
  Link2,
  List,
  Lock,
  LogIn,
  LogOut,
  Plus,
  QrCode,
  RefreshCw,
  ShieldAlert,
} from "lucide-react";
import type { Dict } from "../i18n";
import { api, formatBytes, formatDuration, isTauriRuntime, proxyThumbUrl } from "../lib/api";
import type {
  AppSettings,
  EnqueueTaskRequest,
  GuestFailure,
  GuestMediaItem,
  TgDialogItem,
  TgMediaMessage,
  TgProxySite,
  TgUserInfo,
} from "../types";

interface Props {
  t: Dict;
  settings: AppSettings;
  onSaveSettings: (s: AppSettings) => Promise<void>;
  prefillUrl?: string;
  onConsumePrefill?: () => void;
  onNotify: (msg: string) => void;
  onNavigateQueue: () => void;
}

function renderProxyUrl(site: TgProxySite, failure?: GuestFailure): string {
  const tpl = site.urlTemplate;
  const needsChannel = tpl.includes("{channel}");
  const channel = (failure?.channel || "").trim();
  const messageId = (failure?.messageId || "").trim();
  if (needsChannel && !channel) {
    try {
      return new URL(tpl.replace(/\{[^}]+\}/g, "")).origin + "/";
    } catch {
      return "https://t.me/";
    }
  }
  let out = tpl
    .replace("{url}", encodeURIComponent(failure?.input || ""))
    .replace("{channel}", encodeURIComponent(channel))
    .replace("{id}", encodeURIComponent(messageId));
  // Clean trailing slash if optional {id} was empty
  if (tpl.includes("{id}") && !messageId) {
    out = out.replace(/\/+$/, "");
  }
  return out;
}

export function TelegramPage({
  t,
  settings,
  onSaveSettings,
  prefillUrl,
  onConsumePrefill,
  onNotify,
  onNavigateQueue,
}: Props) {
  // Default directly to "links" (zero-login mode) until MTProto login is detected!
  const [mode, setMode] = useState<"groups" | "links">("links");
  const modeTouchedRef = useRef(false);
  const [viewMode, setViewMode] = useState<"list" | "grid">(() => {
    const saved = localStorage.getItem("mv_tg_view_mode");
    return saved === "list" ? "list" : "grid";
  });
  const changeViewMode = (m: "list" | "grid") => {
    setViewMode(m);
    localStorage.setItem("mv_tg_view_mode", m);
  };
  const [user, setUser] = useState<TgUserInfo>({ authorized: false });
  const [dialogs, setDialogs] = useState<TgDialogItem[]>([]);
  const [chatQuery, setChatQuery] = useState("");
  const [activeDialog, setActiveDialog] = useState<TgDialogItem | null>(null);
  const [messages, setMessages] = useState<TgMediaMessage[]>([]);
  const [nextOffset, setNextOffset] = useState(0);
  const [mediaFilter, setMediaFilter] = useState("all");
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());

  // Links & zero-login guest mode
  const [linksText, setLinksText] = useState("");
  const [expandAlbums, setExpandAlbums] = useState(true);
  const [loading, setLoading] = useState(false);
  const [guestItems, setGuestItems] = useState<GuestMediaItem[]>([]);
  const [selectedGuestIds, setSelectedGuestIds] = useState<Set<string>>(new Set());
  const [guestFailures, setGuestFailures] = useState<GuestFailure[]>([]);
  const [brokenGuestThumbs, setBrokenGuestThumbs] = useState<Set<string>>(new Set());
  const [showAddSite, setShowAddSite] = useState(false);
  const [customSiteName, setCustomSiteName] = useState("");
  const [customSiteUrl, setCustomSiteUrl] = useState("");

  // Auth modal state
  const [showAuthModal, setShowAuthModal] = useState(false);
  const [authTab, setAuthTab] = useState<"qr" | "phone">("qr");
  const [qrUrl, setQrUrl] = useState("");
  const [qrImgData, setQrImgData] = useState("");
  const [qrExpiresAt, setQrExpiresAt] = useState<number>(0);
  const [qrRemaining, setQrRemaining] = useState<number>(0);
  const [phone, setPhone] = useState("");
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [phoneStep, setPhoneStep] = useState<"phone" | "code" | "2fa">("phone");

  const refreshAuth = async () => {
    if (!isTauriRuntime()) return;
    try {
      const info = await api.tgAuthStatus();
      setUser(info);
      if (info.authorized) {
        if (!modeTouchedRef.current) {
          setMode("groups");
        }
        const list = await api.tgListDialogs(300);
        setDialogs(list);
      }
    } catch {
      setUser({ authorized: false });
    }
  };

  useEffect(() => {
    refreshAuth();
    if (!isTauriRuntime()) return;
    const unsubs: Array<() => void> = [];
    api
      .listenEvent<{ url: string; expires_at?: number }>("tg:qr_token", async (d) => {
        setQrUrl(d.url);
        if (d.expires_at) setQrExpiresAt(d.expires_at);
        try {
          const dataUrl = await QRCode.toDataURL(d.url, { width: 220, margin: 2 });
          setQrImgData(dataUrl);
        } catch {
          setQrImgData("");
        }
      })
      .then((u) => unsubs.push(u));
    api
      .listenEvent<{ status: string; error?: string; user?: TgUserInfo }>("tg:qr_status", (d) => {
        if (d.status === "authorized") {
          setShowAuthModal(false);
          setQrImgData("");
          setQrUrl("");
          setMode("groups");
          refreshAuth();
          onNotify("Telegram MTProto authorized");
        } else if (d.status === "need_password") {
          setAuthTab("phone");
          setPhoneStep("2fa");
        } else if (d.error) {
          onNotify(d.error);
        }
      })
      .then((u) => unsubs.push(u));
    return () => unsubs.forEach((u) => u());
  }, []);

  // QR countdown ticker
  useEffect(() => {
    if (!qrExpiresAt || !showAuthModal) return;
    const tick = () => {
      const rem = Math.max(0, qrExpiresAt - Math.floor(Date.now() / 1000));
      setQrRemaining(rem);
    };
    tick();
    const id = setInterval(tick, 1000);
    return () => clearInterval(id);
  }, [qrExpiresAt, showAuthModal]);

  // Escape closes auth modal
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && showAuthModal) setShowAuthModal(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [showAuthModal]);

  useEffect(() => {
    if (prefillUrl) {
      modeTouchedRef.current = true;
      setMode("links");
      setLinksText((prev) => (prev ? `${prev}\n${prefillUrl}` : prefillUrl));
      onConsumePrefill?.();
    }
  }, [prefillUrl, onConsumePrefill]);

  const loadMessages = async (
    dlg: TgDialogItem,
    offsetId = 0,
    append = false,
    filterOverride?: string
  ) => {
    setLoading(true);
    try {
      const res = await api.tgListMessages({
        peerType: dlg.peer_type,
        chatId: dlg.id,
        accessHash: dlg.access_hash,
        offsetId,
        limit: 50,
        mediaFilter: filterOverride ?? mediaFilter,
        query: "",
      });
      setMessages((prev) => (append ? [...prev, ...res.items] : res.items));
      setNextOffset(res.next_offset);
    } catch (e) {
      onNotify(String(e));
    } finally {
      setLoading(false);
    }
  };

  const handleSelectDialog = (dlg: TgDialogItem) => {
    setActiveDialog(dlg);
    setSelectedIds(new Set());
    loadMessages(dlg, 0, false);
  };

  const handleSubscribeDialog = async () => {
    if (!activeDialog) return;
    try {
      await api.addSubscription(
        "TG",
        String(activeDialog.id),
        activeDialog.title,
        JSON.stringify({
          peerType: activeDialog.peer_type,
          chatId: activeDialog.id,
          accessHash: activeDialog.access_hash,
        })
      );
      onNotify(`+ ${activeDialog.title}`);
    } catch (e) {
      onNotify(String(e));
    }
  };

  const toggleMsg = (m: TgMediaMessage) => {
    const key = `${m.chat_id}:${m.message_id}`;
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const toggleGuestItem = (id: string) => {
    setSelectedGuestIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const enqueueTgMessages = async (list: TgMediaMessage[], authorName: string) => {
    if (!list.length) return;
    const reqs: EnqueueTaskRequest[] = list.map((m) => {
      const ext = m.file_name.includes(".") ? m.file_name.split(".").pop() || "mp4" : "mp4";
      return {
        platform: "TG",
        engine: "gotd/td · MTProto",
        title: m.file_name,
        author: authorName || `chat_${m.chat_id}`,
        sourceUrl: `tg://${m.chat_id}/${m.message_id}`,
        archiveKey: `TG:${m.chat_id}:${m.message_id}`,
        mediaId: String(m.message_id),
        ext,
        isLivestream: false,
        payload: {
          peerType: m.peer_type,
          chatId: m.chat_id,
          accessHash: m.access_hash,
          messageId: m.message_id,
          caption: m.caption || m.file_name,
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

  const enqueueGuestItems = async (itemsToQueue: GuestMediaItem[]) => {
    if (!itemsToQueue.length) return;
    const reqs: EnqueueTaskRequest[] = itemsToQueue.map((item) => ({
      platform: "TG",
      engine: item.mediaType === "photo" ? "guest · photo" : "guest · video",
      title: item.title,
      author: item.channel || "PublicTelegram",
      sourceUrl: item.mediaUrl,
      archiveKey: `TG_GUEST:${item.id}`,
      mediaId: item.id,
      ext: item.ext || (item.mediaType === "photo" ? "jpg" : "mp4"),
      isLivestream: false,
      payload: {
        directMedia: true,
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

  const handleResolveLinks = async () => {
    const lines = linksText
      .split("\n")
      .map((l) => l.trim())
      .filter(Boolean);
    if (!lines.length) return;
    setLoading(true);
    try {
      if (!user.authorized) {
        setBrokenGuestThumbs(new Set());
        const res = await api.tgGuestInspect(lines);
        setGuestItems(res.items);
        setSelectedGuestIds(new Set(res.items.map((x) => x.id)));
        setGuestFailures(res.failures);
        if (res.items.length > 0) {
          onNotify(`+${res.items.length} media ready`);
        } else if (res.failures.length > 0) {
          onNotify(res.failures[0].reason);
        }
      } else {
        const items = await api.tgResolveLinks(lines, expandAlbums);
        if (!items.length) {
          onNotify("No downloadable media found in provided links.");
        } else {
          await enqueueTgMessages(items, "TelegramLinks");
        }
      }
    } catch (e) {
      onNotify(String(e));
    } finally {
      setLoading(false);
    }
  };

  const handleOpenFallbackSite = async (site: TgProxySite, failure?: GuestFailure) => {
    const linkToCopy =
      failure?.input ||
      linksText
        .split("\n")
        .map((l) => l.trim())
        .find(Boolean) ||
      "";
    if (linkToCopy && navigator.clipboard) {
      try {
        await navigator.clipboard.writeText(linkToCopy);
      } catch {
        // ignore clipboard write error
      }
    }
    const targetUrl = renderProxyUrl(site, failure);
    try {
      await api.launchBrowserLogin("default", targetUrl);
      onNotify(`${t.tg.guestCopiedOpen}: ${site.name}`);
    } catch (e) {
      onNotify(String(e));
    }
  };

  const handleQuickAddSite = async () => {
    const name = customSiteName.trim();
    const urlTemplate = customSiteUrl.trim();
    if (!name || !urlTemplate) return;
    if (!(urlTemplate.startsWith("http://") || urlTemplate.startsWith("https://"))) {
      onNotify("URL must start with http:// or https://");
      return;
    }
    const nextProxies: TgProxySite[] = [
      ...(settings.tgGuestProxies || []),
      { name, urlTemplate, kind: "web", enabled: true },
    ];
    await onSaveSettings({ ...settings, tgGuestProxies: nextProxies });
    setCustomSiteName("");
    setCustomSiteUrl("");
    setShowAddSite(false);
  };

  const enabledProxySites = (settings.tgGuestProxies || []).filter((s) => s.enabled);
  const suggestProxyFailures = guestFailures.filter((f) => f.suggestProxySites);
  const filteredDialogs = dialogs.filter(
    (d) =>
      d.title.toLowerCase().includes(chatQuery.toLowerCase()) ||
      (d.username || "").toLowerCase().includes(chatQuery.toLowerCase())
  );

  return (
    <div className="p-4 md:p-5 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="inline-flex rounded-lg bg-card p-1 border border-border text-xs">
          <button
            onClick={() => {
              modeTouchedRef.current = true;
              setMode("links");
            }}
            className={`px-3 py-1.5 rounded-md font-medium cursor-pointer transition ${
              mode === "links" ? "bg-primary text-primary-fg" : "text-muted"
            }`}
          >
            {t.tg.modeLinks}
          </button>
          <button
            onClick={() => {
              modeTouchedRef.current = true;
              setMode("groups");
            }}
            className={`px-3 py-1.5 rounded-md font-medium cursor-pointer transition ${
              mode === "groups" ? "bg-primary text-primary-fg" : "text-muted"
            }`}
          >
            {t.tg.modeGroups}
          </button>
        </div>

        <div className="flex items-center gap-2 text-xs">
          {user.authorized ? (
            <>
              <span className="px-2.5 py-1 rounded-full bg-success/15 text-success font-medium">
                {t.tg.loggedIn}: {user.first_name} {user.username ? `(@${user.username})` : ""}
              </span>
              <button
                onClick={async () => {
                  await api.tgLogout();
                  setUser({ authorized: false });
                  setDialogs([]);
                  setMessages([]);
                  setMode("links");
                }}
                className="px-3 py-1.5 rounded-lg bg-card border border-border hover:border-error text-muted hover:text-error cursor-pointer flex items-center gap-1"
              >
                <LogOut className="w-3.5 h-3.5" />
                {t.tg.logoutBtn}
              </button>
            </>
          ) : (
            <>
              <span className="px-2.5 py-1 rounded-full bg-primary/10 text-primary font-medium">
                {t.tg.guestMode}
              </span>
              <button
                onClick={() => setShowAuthModal(true)}
                className="px-3 py-1.5 rounded-lg bg-card border border-border hover:border-primary font-medium cursor-pointer flex items-center gap-1.5"
              >
                <LogIn className="w-3.5 h-3.5" />
                {t.tg.loginBtn}
              </button>
            </>
          )}
        </div>
      </div>

      {!user.authorized && (
        <div className="rounded-xl p-3.5 bg-primary/10 border border-primary/30 text-xs flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <ShieldAlert className="w-4 h-4 text-primary shrink-0" />
            <span className="leading-relaxed">{t.tg.guestBanner}</span>
          </div>
        </div>
      )}

      {mode === "groups" ? (
        !user.authorized ? (
          <div className="bg-card border border-border rounded-xl p-8 text-center space-y-3">
            <p className="text-xs text-muted max-w-lg mx-auto leading-relaxed">
              {t.tg.guestGroupsHint}
            </p>
            <div className="flex flex-wrap justify-center gap-2 text-xs">
              <button
                onClick={() => setMode("links")}
                className="px-4 py-2 rounded-lg bg-primary text-primary-fg font-semibold hover:opacity-90 cursor-pointer"
              >
                {t.tg.modeLinks}
              </button>
              <button
                onClick={() => setShowAuthModal(true)}
                className="px-4 py-2 rounded-lg bg-secondary border border-border hover:border-primary cursor-pointer"
              >
                {t.tg.loginBtn}
              </button>
            </div>
          </div>
        ) : (
          <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
            <div className="lg:col-span-4 bg-card border border-border rounded-xl p-3 space-y-2.5">
              <div className="flex items-center gap-2">
                <input
                  value={chatQuery}
                  onChange={(e) => setChatQuery(e.target.value)}
                  placeholder={t.tg.searchChats}
                  className="flex-1 px-3 py-1.5 rounded-lg bg-bg border border-border text-xs focus:outline-none focus:border-primary"
                />
                <button
                  onClick={refreshAuth}
                  title={t.tg.refreshChats}
                  className="p-1.5 rounded-lg bg-secondary border border-border hover:border-primary cursor-pointer"
                >
                  <RefreshCw className="w-3.5 h-3.5" />
                </button>
              </div>
              <div className="space-y-1.5 max-h-[520px] overflow-y-auto">
                {filteredDialogs.map((d) => {
                  const active = activeDialog?.id === d.id;
                  return (
                    <button
                      key={d.id}
                      onClick={() => handleSelectDialog(d)}
                      className={`w-full text-left p-2.5 rounded-lg border transition cursor-pointer ${
                        active ? "border-primary bg-primary/10" : "border-transparent hover:bg-secondary"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-medium text-xs truncate">{d.title}</span>
                        <div className="flex items-center gap-1 shrink-0">
                          {d.no_forwards && <Lock className="w-3 h-3 text-warning" />}
                          <span className="px-1.5 py-0.5 rounded text-[11px] bg-bg border border-border text-muted">
                            {d.is_forum ? "Forum" : d.is_private ? "Private" : "Public"}
                          </span>
                        </div>
                      </div>
                      <div className="text-[11px] text-muted mt-0.5 truncate font-mono">
                        {d.username ? `@${d.username}` : `/c/${d.id}`}
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="lg:col-span-8 bg-card border border-border rounded-xl p-4 flex flex-col gap-3">
              <div className="flex flex-wrap items-center justify-between gap-2 pb-3 border-b border-border">
                <div className="min-w-0">
                  <h3 className="font-semibold text-sm truncate">{activeDialog?.title || "—"}</h3>
                  <p className="text-xs text-muted mt-0.5">
                    {activeDialog
                      ? `${activeDialog.peer_type} · ${activeDialog.username ? `@${activeDialog.username}` : `/c/${activeDialog.id}`}`
                      : t.tg.searchChats}
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  <div className="inline-flex rounded-md bg-bg p-0.5 border border-border">
                    <button
                      onClick={() => changeViewMode("grid")}
                      title={t.x.viewGrid}
                      className={`p-1 rounded cursor-pointer transition ${
                        viewMode === "grid" ? "bg-primary text-primary-fg" : "text-muted hover:text-fg"
                      }`}
                    >
                      <LayoutGrid className="w-3.5 h-3.5" />
                    </button>
                    <button
                      onClick={() => changeViewMode("list")}
                      title={t.x.viewList}
                      className={`p-1 rounded cursor-pointer transition ${
                        viewMode === "list" ? "bg-primary text-primary-fg" : "text-muted hover:text-fg"
                      }`}
                    >
                      <List className="w-3.5 h-3.5" />
                    </button>
                  </div>

                  <select
                    value={mediaFilter}
                    onChange={(e) => {
                      const nextFilter = e.target.value;
                      setMediaFilter(nextFilter);
                      if (activeDialog) loadMessages(activeDialog, 0, false, nextFilter);
                    }}
                    className="px-2.5 py-1.5 rounded-lg bg-bg border border-border text-xs"
                  >
                    <option value="all">{t.tg.filterAll}</option>
                    <option value="video">{t.tg.filterVideo}</option>
                    <option value="photo">{t.tg.filterPhoto}</option>
                    <option value="document">{t.tg.filterDoc}</option>
                  </select>
                  {activeDialog && (
                    <button
                      onClick={handleSubscribeDialog}
                      className="px-2.5 py-1.5 rounded-lg bg-secondary border border-border hover:border-success cursor-pointer flex items-center gap-1"
                    >
                      <Plus className="w-3.5 h-3.5" />
                      <span>{t.tg.subscribeChat}</span>
                    </button>
                  )}
                  {messages.length > 0 && (
                    <>
                      <button
                        onClick={() =>
                          setSelectedIds(new Set(messages.map((m) => `${m.chat_id}:${m.message_id}`)))
                        }
                        className="px-2.5 py-1.5 rounded-lg bg-bg border border-border hover:border-primary cursor-pointer"
                      >
                        {t.tg.selectPage}
                      </button>
                      {selectedIds.size > 0 && (
                        <button
                          onClick={() => setSelectedIds(new Set())}
                          className="px-2.5 py-1.5 rounded-lg bg-bg border border-border hover:border-primary cursor-pointer"
                        >
                          {t.tg.clearSel}
                        </button>
                      )}
                    </>
                  )}
                  <button
                    onClick={() =>
                      enqueueTgMessages(
                        messages.filter((m) => selectedIds.has(`${m.chat_id}:${m.message_id}`)),
                        activeDialog?.title || "Telegram"
                      )
                    }
                    disabled={selectedIds.size === 0}
                    className="px-3 py-1.5 rounded-lg bg-primary text-primary-fg font-medium disabled:opacity-50 cursor-pointer flex items-center gap-1"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>
                      {t.tg.downloadSelected} ({selectedIds.size})
                    </span>
                  </button>
                </div>
              </div>

              {viewMode === "list" ? (
                <div className="space-y-2 max-h-[460px] overflow-y-auto">
                  {messages.map((m) => {
                    const key = `${m.chat_id}:${m.message_id}`;
                    const checked = selectedIds.has(key);
                    const dur = formatDuration(m.duration);
                    return (
                      <div
                        key={key}
                        onClick={() => toggleMsg(m)}
                        className={`flex items-center justify-between gap-3 p-2.5 rounded-lg bg-bg border cursor-pointer transition ${
                          checked ? "border-primary bg-primary/5" : "border-border hover:border-primary/60"
                        }`}
                      >
                        <div className="flex items-center gap-3 min-w-0">
                          <input
                            type="checkbox"
                            checked={checked}
                            onClick={(e) => e.stopPropagation()}
                            onChange={() => toggleMsg(m)}
                            className="w-4 h-4 accent-primary shrink-0"
                          />
                          <div className="w-12 h-9 rounded-md bg-secondary/60 border border-border overflow-hidden flex items-center justify-center shrink-0">
                            {m.thumb_base64 ? (
                              <img
                                src={m.thumb_base64}
                                alt={m.file_name}
                                className="w-full h-full object-cover"
                              />
                            ) : m.media_type === "photo" ? (
                              <ImageIcon className="w-4 h-4 text-muted" />
                            ) : (
                              <Film className="w-4 h-4 text-muted" />
                            )}
                          </div>
                          <div className="min-w-0">
                            <div className="text-xs font-medium truncate">{m.file_name}</div>
                            <div className="text-[11px] text-muted mt-0.5 truncate">
                              {m.media_type.toUpperCase()}
                              {dur ? ` · ${dur}` : ""}
                              {m.width && m.height ? ` · ${m.width}×${m.height}` : ""}
                              {m.caption ? ` · ${m.caption.slice(0, 60)}` : ""}
                            </div>
                          </div>
                        </div>
                        <span className="text-xs font-mono text-muted shrink-0">
                          {formatBytes(m.size_bytes)}
                        </span>
                      </div>
                    );
                  })}
                </div>
              ) : (
                <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 gap-2.5 max-h-[460px] overflow-y-auto pr-0.5">
                  {messages.map((m) => {
                    const key = `${m.chat_id}:${m.message_id}`;
                    const checked = selectedIds.has(key);
                    const dur = formatDuration(m.duration);
                    return (
                      <div
                        key={key}
                        onClick={() => toggleMsg(m)}
                        className={`rounded-xl bg-bg border overflow-hidden cursor-pointer transition hover:border-primary ${
                          checked ? "border-primary ring-2 ring-primary/30" : "border-border"
                        }`}
                      >
                        <div className="relative aspect-video bg-secondary/50 flex items-center justify-center overflow-hidden">
                          {m.thumb_base64 ? (
                            <img
                              src={m.thumb_base64}
                              alt={m.file_name}
                              className="w-full h-full object-cover"
                            />
                          ) : m.media_type === "photo" ? (
                            <ImageIcon className="w-7 h-7 text-muted" />
                          ) : (
                            <Film className="w-7 h-7 text-muted" />
                          )}
                          <input
                            type="checkbox"
                            checked={checked}
                            onClick={(e) => e.stopPropagation()}
                            onChange={() => toggleMsg(m)}
                            className="w-4 h-4 accent-primary absolute top-2 left-2 cursor-pointer z-10"
                          />
                          <span className="px-1.5 py-0.5 rounded text-[10px] font-medium bg-bg/85 border border-border absolute top-2 right-2 z-10">
                            {m.media_type.toUpperCase()}
                          </span>
                          <span className="px-1.5 py-0.5 rounded text-[10px] font-mono bg-bg/85 border border-border absolute bottom-2 right-2 z-10">
                            {dur ? `${dur} · ` : ""}
                            {formatBytes(m.size_bytes)}
                          </span>
                        </div>
                        <div className="p-2.5 space-y-0.5">
                          <div className="text-xs font-medium truncate">{m.file_name}</div>
                          <div className="text-[11px] text-muted truncate">
                            {m.caption || (m.width && m.height ? `${m.width}×${m.height}` : `#${m.message_id}`)}
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}

              {activeDialog && nextOffset > 0 && (
                <button
                  onClick={() => loadMessages(activeDialog, nextOffset, true)}
                  disabled={loading}
                  className="w-full py-2 rounded-lg bg-secondary border border-border hover:border-primary text-xs font-medium cursor-pointer"
                >
                  {t.tg.loadMore}
                </button>
              )}
            </div>
          </div>
        )
      ) : (
        <div className="space-y-4">
          {/* Batch Link Input Card */}
          <div className="bg-card border border-border rounded-xl p-4 space-y-3">
            <label className="text-sm font-medium flex items-center gap-2">
              <Link2 className="w-4 h-4 text-primary" />
              <span>{t.tg.linksLabel}</span>
            </label>
            <textarea
              rows={4}
              value={linksText}
              onChange={(e) => setLinksText(e.target.value)}
              placeholder={"https://t.me/channel_name/1234\nhttps://t.me/channel_name/100-105\n@public_channel"}
              className="w-full p-3 rounded-lg bg-bg border border-border font-mono text-xs focus:outline-none focus:border-primary"
            />
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
              {user.authorized ? (
                <label className="inline-flex items-center gap-2 text-muted cursor-pointer">
                  <input
                    type="checkbox"
                    checked={expandAlbums}
                    onChange={(e) => setExpandAlbums(e.target.checked)}
                    className="accent-primary"
                  />
                  {t.tg.expandAlbums}
                </label>
              ) : (
                <span className="text-muted">
                  {enabledProxySites.length > 0
                    ? `${t.settings.tgProxyTitle}: ${enabledProxySites.length}`
                    : ""}
                </span>
              )}
              <button
                onClick={handleResolveLinks}
                disabled={loading}
                className="px-4 py-2 rounded-lg bg-primary text-primary-fg font-semibold hover:opacity-90 disabled:opacity-50 cursor-pointer"
              >
                {loading
                  ? "..."
                  : user.authorized
                  ? t.tg.parseLinksLoggedInBtn
                  : t.tg.parseLinksBtn}
              </button>
            </div>
          </div>

          {/* Guest Parsed Media Results (Grid / List with Thumbnails) */}
          {!user.authorized && guestItems.length > 0 && (
            <div className="bg-card border border-border rounded-xl p-4 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2 pb-2 border-b border-border text-xs">
                <div className="flex items-center gap-2">
                  <span className="font-semibold text-sm">{t.tg.guestParsedTitle}</span>
                  <span className="px-1.5 py-0.5 rounded bg-secondary font-mono text-muted">
                    {guestItems.length}
                  </span>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <div className="inline-flex rounded-md bg-bg p-0.5 border border-border">
                    <button
                      onClick={() => changeViewMode("grid")}
                      title={t.x.viewGrid}
                      className={`p-1 rounded cursor-pointer transition ${
                        viewMode === "grid" ? "bg-primary text-primary-fg" : "text-muted hover:text-fg"
                      }`}
                    >
                      <LayoutGrid className="w-3.5 h-3.5" />
                    </button>
                    <button
                      onClick={() => changeViewMode("list")}
                      title={t.x.viewList}
                      className={`p-1 rounded cursor-pointer transition ${
                        viewMode === "list" ? "bg-primary text-primary-fg" : "text-muted hover:text-fg"
                      }`}
                    >
                      <List className="w-3.5 h-3.5" />
                    </button>
                  </div>
                  <button
                    onClick={() => setSelectedGuestIds(new Set(guestItems.map((i) => i.id)))}
                    className="px-2.5 py-1.5 rounded-lg bg-bg border border-border hover:border-primary cursor-pointer"
                  >
                    {t.tg.selectPage}
                  </button>
                  <button
                    onClick={() => setSelectedGuestIds(new Set())}
                    className="px-2.5 py-1.5 rounded-lg bg-bg border border-border hover:border-primary cursor-pointer"
                  >
                    {t.tg.clearSel}
                  </button>
                  <button
                    onClick={() =>
                      enqueueGuestItems(guestItems.filter((i) => selectedGuestIds.has(i.id)))
                    }
                    disabled={selectedGuestIds.size === 0}
                    className="px-3 py-1.5 rounded-lg bg-primary text-primary-fg font-semibold disabled:opacity-50 cursor-pointer flex items-center gap-1"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>
                      {t.tg.downloadSelected} ({selectedGuestIds.size})
                    </span>
                  </button>
                </div>
              </div>

              {viewMode === "grid" ? (
                <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
                  {guestItems.map((item) => {
                    const checked = selectedGuestIds.has(item.id);
                    const thumbBroken = brokenGuestThumbs.has(item.id);
                    return (
                      <div
                        key={item.id}
                        onClick={() => toggleGuestItem(item.id)}
                        className={`rounded-xl bg-bg border overflow-hidden cursor-pointer transition hover:border-primary ${
                          checked ? "border-primary ring-2 ring-primary/30" : "border-border"
                        }`}
                      >
                        <div className="relative aspect-video bg-secondary/50 flex items-center justify-center overflow-hidden">
                          {item.thumbnailUrl && !thumbBroken ? (
                            <img
                              src={proxyThumbUrl(item.thumbnailUrl)}
                              alt={item.title}
                              loading="lazy"
                              onError={() =>
                                setBrokenGuestThumbs((prev) => new Set(prev).add(item.id))
                              }
                              className="w-full h-full object-cover"
                            />
                          ) : item.mediaType === "photo" ? (
                            <ImageIcon className="w-7 h-7 text-muted" />
                          ) : (
                            <Film className="w-7 h-7 text-muted" />
                          )}
                          <input
                            type="checkbox"
                            checked={checked}
                            onClick={(e) => e.stopPropagation()}
                            onChange={() => toggleGuestItem(item.id)}
                            className="w-4 h-4 accent-primary absolute top-2 left-2 cursor-pointer z-10"
                          />
                          <span className="px-1.5 py-0.5 rounded text-[10px] font-medium bg-bg/85 border border-border absolute top-2 right-2 z-10">
                            {item.mediaType.toUpperCase()}
                          </span>
                        </div>
                        <div className="p-2.5 space-y-0.5">
                          <div className="text-xs font-medium truncate">{item.title}</div>
                          <div className="text-[11px] text-muted font-mono truncate">
                            @{item.channel} #{item.messageId}
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              ) : (
                <div className="space-y-2">
                  {guestItems.map((item) => {
                    const checked = selectedGuestIds.has(item.id);
                    const thumbBroken = brokenGuestThumbs.has(item.id);
                    return (
                      <div
                        key={item.id}
                        onClick={() => toggleGuestItem(item.id)}
                        className={`flex items-center justify-between gap-3 p-2.5 rounded-lg bg-bg border cursor-pointer transition ${
                          checked ? "border-primary bg-primary/5" : "border-border hover:border-primary/60"
                        }`}
                      >
                        <div className="flex items-center gap-3 min-w-0">
                          <input
                            type="checkbox"
                            checked={checked}
                            onClick={(e) => e.stopPropagation()}
                            onChange={() => toggleGuestItem(item.id)}
                            className="w-4 h-4 accent-primary shrink-0"
                          />
                          <div className="w-12 h-9 rounded-md bg-secondary/60 border border-border overflow-hidden flex items-center justify-center shrink-0">
                            {item.thumbnailUrl && !thumbBroken ? (
                              <img
                                src={proxyThumbUrl(item.thumbnailUrl)}
                                alt={item.title}
                                loading="lazy"
                                onError={() =>
                                  setBrokenGuestThumbs((prev) => new Set(prev).add(item.id))
                                }
                                className="w-full h-full object-cover"
                              />
                            ) : item.mediaType === "photo" ? (
                              <ImageIcon className="w-4 h-4 text-muted" />
                            ) : (
                              <Film className="w-4 h-4 text-muted" />
                            )}
                          </div>
                          <div className="min-w-0">
                            <div className="text-xs font-medium truncate">{item.title}</div>
                            <div className="text-[11px] text-muted font-mono truncate">
                              {item.mediaType.toUpperCase()} · @{item.channel} #{item.messageId}
                            </div>
                          </div>
                        </div>
                        <span className="text-[11px] font-mono text-muted shrink-0">
                          .{item.ext}
                        </span>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {/* Fallback Proxy / Parser Websites Panel (auto-shown when direct guest extraction misses) */}
          {!user.authorized && guestFailures.length > 0 && (
            <div className="bg-card border border-warning/50 rounded-xl p-4 space-y-3 text-xs">
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="flex items-start gap-2">
                  <AlertTriangle className="w-4 h-4 text-warning shrink-0 mt-0.5" />
                  <div>
                    <h4 className="font-semibold text-sm text-warning">
                      {t.tg.guestFallbackTitle}
                    </h4>
                    <p className="text-muted mt-0.5 leading-relaxed">{t.tg.guestFallbackHint}</p>
                  </div>
                </div>
                <button
                  onClick={() => setShowAddSite((v) => !v)}
                  className="px-2.5 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1 shrink-0"
                >
                  <Plus className="w-3.5 h-3.5" />
                  <span>{t.tg.guestAddSiteBtn}</span>
                </button>
              </div>

              {/* Failing links list */}
              <div className="space-y-1.5">
                {guestFailures.map((fail, idx) => (
                  <div
                    key={`${fail.input}-${idx}`}
                    className="p-2.5 rounded-lg bg-bg border border-border space-y-1"
                  >
                    <div className="font-mono text-[11px] text-fg break-all">{fail.input}</div>
                    <div className="text-muted">{fail.reason}</div>
                  </div>
                ))}
              </div>

              {/* Clickable Proxy / Parser Websites */}
              {suggestProxyFailures.length > 0 && enabledProxySites.length > 0 && (
                <div className="flex flex-wrap gap-2 pt-1">
                  {enabledProxySites.map((site, idx) => (
                    <button
                      key={`${site.name}-${idx}`}
                      onClick={() => handleOpenFallbackSite(site, suggestProxyFailures[0])}
                      className="px-3 py-2 rounded-lg bg-primary/10 border border-primary/40 hover:bg-primary/20 text-primary font-medium cursor-pointer flex items-center gap-1.5 transition"
                    >
                      <Globe className="w-3.5 h-3.5" />
                      <span>{site.name}</span>
                      <ExternalLink className="w-3 h-3 opacity-80" />
                    </button>
                  ))}
                </div>
              )}

              {/* Quick inline add custom proxy site */}
              {showAddSite && (
                <div className="grid grid-cols-1 sm:grid-cols-12 gap-2 pt-2 border-t border-border">
                  <input
                    value={customSiteName}
                    onChange={(e) => setCustomSiteName(e.target.value)}
                    placeholder={t.settings.tgProxyNamePh}
                    className="sm:col-span-4 px-2.5 py-1.5 rounded-lg bg-bg border border-border text-xs"
                  />
                  <input
                    value={customSiteUrl}
                    onChange={(e) => setCustomSiteUrl(e.target.value)}
                    placeholder={t.settings.tgProxyUrlPh}
                    className="sm:col-span-6 px-2.5 py-1.5 rounded-lg bg-bg border border-border font-mono text-xs"
                  />
                  <button
                    onClick={handleQuickAddSite}
                    className="sm:col-span-2 px-3 py-1.5 rounded-lg bg-primary text-primary-fg font-medium hover:opacity-90 cursor-pointer"
                  >
                    {t.settings.tgProxyAdd}
                  </button>
                </div>
              )}
            </div>
          )}
        </div>
      )}

      {/* Telegram MTProto Auth Modal with Scannable QR Code */}
      {showAuthModal && (
        <div
          onClick={() => setShowAuthModal(false)}
          className="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="bg-card border border-border rounded-2xl max-w-md w-full p-5 space-y-4 shadow-2xl"
          >
            <div className="flex items-center justify-between">
              <h3 className="font-semibold text-sm">{t.tg.authModalTitle}</h3>
              <button
                onClick={() => setShowAuthModal(false)}
                className="text-muted hover:text-fg text-sm cursor-pointer"
              >
                ✕
              </button>
            </div>
            <p className="text-xs text-muted">{t.tg.needApiHint}</p>

            <div className="inline-flex w-full rounded-lg bg-bg p-1 border border-border text-xs">
              <button
                onClick={() => setAuthTab("qr")}
                className={`flex-1 py-1.5 rounded-md cursor-pointer ${
                  authTab === "qr" ? "bg-primary text-primary-fg font-medium" : "text-muted"
                }`}
              >
                {t.tg.authQrTab}
              </button>
              <button
                onClick={() => setAuthTab("phone")}
                className={`flex-1 py-1.5 rounded-md cursor-pointer ${
                  authTab === "phone" ? "bg-primary text-primary-fg font-medium" : "text-muted"
                }`}
              >
                {t.tg.authPhoneTab}
              </button>
            </div>

            {authTab === "qr" ? (
              <div className="space-y-3 text-center">
                <p className="text-xs text-muted">{t.tg.qrHint}</p>
                {qrImgData ? (
                  <div className="flex flex-col items-center gap-2">
                    <div className="p-3 rounded-xl bg-white border border-border shadow-xs inline-block">
                      <img src={qrImgData} alt="Telegram QR Login" className="w-52 h-52" />
                    </div>
                    {qrRemaining > 0 && (
                      <div className="text-xs text-muted font-mono">
                        {t.tg.qrExpires} {qrRemaining}s
                      </div>
                    )}
                    <button
                      onClick={async () => {
                        try {
                          await api.tgStartQrLogin();
                        } catch (e) {
                          onNotify(String(e));
                        }
                      }}
                      className="px-3 py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-xs font-medium cursor-pointer inline-flex items-center gap-1.5"
                    >
                      <RefreshCw className="w-3.5 h-3.5" />
                      <span>{t.tg.qrRefresh}</span>
                    </button>
                  </div>
                ) : (
                  <button
                    onClick={async () => {
                      try {
                        await api.tgStartQrLogin();
                      } catch (e) {
                        onNotify(String(e));
                      }
                    }}
                    className="w-full py-2.5 rounded-lg bg-primary text-primary-fg text-xs font-semibold cursor-pointer flex items-center justify-center gap-2"
                  >
                    <QrCode className="w-4 h-4" />
                    <span>{t.tg.qrGenerate}</span>
                  </button>
                )}
                {qrUrl && !qrImgData && (
                  <div className="p-2 rounded bg-bg border border-border font-mono text-[11px] break-all">
                    {qrUrl}
                  </div>
                )}
              </div>
            ) : (
              <div className="space-y-3">
                {phoneStep === "phone" && (
                  <>
                    <input
                      value={phone}
                      onChange={(e) => setPhone(e.target.value)}
                      placeholder={t.tg.phonePlaceholder}
                      className="w-full px-3 py-2 rounded-lg bg-bg border border-border text-xs font-mono"
                    />
                    <button
                      onClick={async () => {
                        try {
                          await api.tgStartPhoneLogin(phone);
                          setPhoneStep("code");
                        } catch (e) {
                          onNotify(String(e));
                        }
                      }}
                      className="w-full py-2 rounded-lg bg-primary text-primary-fg text-xs font-semibold cursor-pointer"
                    >
                      {t.tg.sendCode}
                    </button>
                  </>
                )}
                {phoneStep === "code" && (
                  <>
                    <input
                      value={code}
                      onChange={(e) => setCode(e.target.value)}
                      placeholder={t.tg.codePlaceholder}
                      className="w-full px-3 py-2 rounded-lg bg-bg border border-border text-xs font-mono"
                    />
                    <button
                      onClick={async () => {
                        try {
                          const r = await api.tgVerifyCode(code);
                          if (r.need_password) {
                            setPhoneStep("2fa");
                          } else {
                            setShowAuthModal(false);
                            setMode("groups");
                            refreshAuth();
                          }
                        } catch (e) {
                          onNotify(String(e));
                        }
                      }}
                      className="w-full py-2 rounded-lg bg-primary text-primary-fg text-xs font-semibold cursor-pointer"
                    >
                      {t.tg.verifyCode}
                    </button>
                  </>
                )}
                {phoneStep === "2fa" && (
                  <>
                    <input
                      type="password"
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      placeholder={t.tg.passwordPlaceholder}
                      className="w-full px-3 py-2 rounded-lg bg-bg border border-border text-xs"
                    />
                    <button
                      onClick={async () => {
                        try {
                          await api.tgVerifyPassword(password);
                          setShowAuthModal(false);
                          setMode("groups");
                          refreshAuth();
                        } catch (e) {
                          onNotify(String(e));
                        }
                      }}
                      className="w-full py-2 rounded-lg bg-primary text-primary-fg text-xs font-semibold cursor-pointer"
                    >
                      {t.tg.verifyPassword}
                    </button>
                  </>
                )}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
