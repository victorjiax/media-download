import { useEffect, useState } from "react";
import { RefreshCw, Trash2 } from "lucide-react";
import type { Dict } from "../i18n";
import { api, isTauriRuntime } from "../lib/api";
import type { SubscriptionRecord } from "../types";

interface Props {
  t: Dict;
  onNotify: (msg: string) => void;
  onNavigateQueue: () => void;
}

export function SubscriptionsPage({ t, onNotify, onNavigateQueue }: Props) {
  const [subs, setSubs] = useState<SubscriptionRecord[]>([]);
  const [syncingId, setSyncingId] = useState<string | null>(null);

  const load = async () => {
    if (!isTauriRuntime()) return;
    try {
      setSubs(await api.listSubscriptions());
    } catch (e) {
      onNotify(String(e));
    }
  };

  useEffect(() => {
    load();
  }, []);

  const syncOne = async (id: string) => {
    setSyncingId(id);
    try {
      const added = await api.syncSubscription(id);
      await load();
      onNotify(`+${added}`);
      if (added > 0) onNavigateQueue();
    } catch (e) {
      onNotify(String(e));
    } finally {
      setSyncingId(null);
    }
  };

  const syncAll = async () => {
    setSyncingId("ALL");
    let total = 0;
    let okCount = 0;
    let failCount = 0;
    let firstErr = "";
    try {
      for (const s of subs) {
        try {
          total += await api.syncSubscription(s.id);
          okCount += 1;
        } catch (err) {
          failCount += 1;
          if (!firstErr) firstErr = `${s.displayName}: ${String(err)}`;
        }
      }
      await load();
      if (failCount === 0) {
        onNotify(`+${total}`);
      } else {
        onNotify(`${okCount}/${subs.length} (+${total}), failed ${failCount}: ${firstErr.slice(0, 80)}`);
      }
      if (total > 0) onNavigateQueue();
    } finally {
      setSyncingId(null);
    }
  };

  return (
    <div className="p-4 md:p-5 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold">{t.subs.title}</h2>
          <p className="text-xs text-muted mt-0.5">{t.subs.subtitle}</p>
        </div>
        <button
          onClick={syncAll}
          disabled={syncingId !== null || subs.length === 0}
          className="px-4 py-2 rounded-lg bg-primary text-primary-fg text-xs font-semibold hover:opacity-90 disabled:opacity-50 cursor-pointer flex items-center gap-1.5"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${syncingId === "ALL" ? "animate-spin" : ""}`} />
          <span>{t.subs.syncAll}</span>
        </button>
      </div>

      {subs.length === 0 ? (
        <div className="py-16 rounded-xl border border-dashed border-border bg-card text-center text-xs text-muted">
          {t.subs.empty}
        </div>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
          {subs.map((s) => (
            <div key={s.id} className="bg-card border border-border rounded-xl p-4 space-y-3">
              <div className="flex items-center justify-between">
                <span className="px-2 py-0.5 rounded bg-secondary text-xs font-bold">{s.platform}</span>
                <button
                  onClick={async () => {
                    await api.deleteSubscription(s.id);
                    await load();
                  }}
                  title={t.subs.remove}
                  className="text-muted hover:text-error cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
              <div>
                <div className="font-semibold text-sm truncate">{s.displayName}</div>
                <div className="text-xs text-muted mt-1">
                  {t.subs.lastSync}: {s.lastSyncAt ? s.lastSyncAt.slice(0, 16).replace("T", " ") : t.subs.never}
                </div>
                <div className="text-xs text-muted font-mono mt-0.5">
                  {t.subs.archived}: {s.archivedCount}
                </div>
              </div>
              <button
                onClick={() => syncOne(s.id)}
                disabled={syncingId !== null}
                className="w-full py-1.5 rounded-lg bg-secondary border border-border hover:border-primary text-xs font-medium cursor-pointer flex items-center justify-center gap-1.5"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${syncingId === s.id ? "animate-spin" : ""}`} />
                <span>{t.subs.syncOne}</span>
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
