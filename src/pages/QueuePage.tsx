import { useMemo, useState } from "react";
import { FolderOpen, Pause, Play, RotateCcw, Search, Square, Trash2 } from "lucide-react";
import type { Dict } from "../i18n";
import { api, formatBytes, formatEta, formatSpeed, isTauriRuntime } from "../lib/api";
import type { DownloadTaskRecord } from "../types";

interface Props {
  t: Dict;
  tasks: DownloadTaskRecord[];
  onRefresh: () => void;
  onNotify: (msg: string) => void;
}

export function QueuePage({ t, tasks, onRefresh, onNotify }: Props) {
  const [filter, setFilter] = useState<"all" | "active" | "done" | "failed">("all");
  const [query, setQuery] = useState("");

  const running = tasks.filter((x) => x.status === "running");
  const doneCount = tasks.filter((x) => x.status === "done").length;
  const failedTasks = tasks.filter((x) => x.status === "error");
  const totalSpeed = running.reduce((acc, x) => acc + (x.speedBps || 0), 0);

  const visibleTasks = useMemo(() => {
    const q = query.trim().toLowerCase();
    return tasks.filter((item) => {
      if (filter === "active" && item.status !== "running" && item.status !== "queued" && item.status !== "paused") {
        return false;
      }
      if (filter === "done" && item.status !== "done") return false;
      if (filter === "failed" && item.status !== "error") return false;
      if (q && !item.title.toLowerCase().includes(q) && !item.platform.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
  }, [tasks, filter, query]);

  const handleOpenFolder = async (filePath: string) => {
    if (!isTauriRuntime() || !filePath) return;
    try {
      await api.revealLocalFile(filePath);
    } catch (e) {
      onNotify(String(e));
    }
  };

  return (
    <div className="p-4 md:p-5 space-y-4">
      {/* Metrics */}
      <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
        <div className="bg-card border border-border rounded-xl p-3.5">
          <div className="text-xs text-muted">{t.queue.totalSpeed}</div>
          <div className="text-xl font-bold font-mono tabular-nums mt-1 text-primary">
            {formatSpeed(totalSpeed)}
          </div>
        </div>
        <div className="bg-card border border-border rounded-xl p-3.5">
          <div className="text-xs text-muted">{t.queue.active}</div>
          <div className="text-xl font-bold font-mono tabular-nums mt-1">{running.length}</div>
        </div>
        <div className="bg-card border border-border rounded-xl p-3.5">
          <div className="text-xs text-muted">{t.queue.done}</div>
          <div className="text-xl font-bold font-mono tabular-nums mt-1 text-success">{doneCount}</div>
        </div>
        <div className="bg-card border border-border rounded-xl p-3.5">
          <div className="text-xs text-muted">{t.queue.failed}</div>
          <div className="text-xl font-bold font-mono tabular-nums mt-1 text-error">
            {failedTasks.length}
          </div>
        </div>
      </div>

      {/* Filter Pills, Search & Bulk Controls */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 text-xs">
        <div className="flex flex-wrap items-center gap-2">
          <div className="inline-flex rounded-lg bg-card p-0.5 border border-border">
            {(["all", "active", "done", "failed"] as const).map((k) => (
              <button
                key={k}
                onClick={() => setFilter(k)}
                className={`px-2.5 py-1.5 rounded-md cursor-pointer transition ${
                  filter === k ? "bg-primary text-primary-fg font-medium" : "text-muted"
                }`}
              >
                {k === "all"
                  ? t.queue.filterAll
                  : k === "active"
                  ? t.queue.filterActive
                  : k === "done"
                  ? t.queue.filterDone
                  : t.queue.filterFailed}
              </button>
            ))}
          </div>
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t.queue.searchPlaceholder}
              className="pl-8 pr-3 py-1.5 rounded-lg bg-card border border-border text-xs focus:outline-none focus:border-primary w-52"
            />
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {failedTasks.length > 0 && (
            <button
              onClick={async () => {
                let errors = 0;
                for (const x of failedTasks) {
                  try {
                    await api.resumeDownloadTask(x.id);
                  } catch {
                    errors += 1;
                  }
                }
                if (errors > 0) onNotify(`Failed to retry ${errors} task(s)`);
                onRefresh();
              }}
              className="px-3 py-1.5 rounded-lg bg-error/10 border border-error/40 text-error hover:bg-error/20 cursor-pointer flex items-center gap-1"
            >
              <RotateCcw className="w-3.5 h-3.5" />
              <span>{t.queue.retryFailed}</span>
            </button>
          )}
          <button
            onClick={async () => {
              let errors = 0;
              for (const x of tasks.filter((k) => k.status === "paused" || k.status === "error")) {
                try {
                  await api.resumeDownloadTask(x.id);
                } catch {
                  errors += 1;
                }
              }
              if (errors > 0) onNotify(`Failed to resume ${errors} task(s)`);
              onRefresh();
            }}
            className="px-3 py-1.5 rounded-lg bg-card border border-border hover:border-primary cursor-pointer"
          >
            {t.queue.resumeAll}
          </button>
          <button
            onClick={async () => {
              let errors = 0;
              for (const x of running) {
                try {
                  await api.pauseDownloadTask(x.id);
                } catch {
                  errors += 1;
                }
              }
              if (errors > 0) onNotify(`Failed to pause ${errors} task(s)`);
              onRefresh();
            }}
            className="px-3 py-1.5 rounded-lg bg-card border border-border hover:border-primary cursor-pointer"
          >
            {t.queue.pauseAll}
          </button>
          <button
            onClick={async () => {
              try {
                await api.clearCompletedTasks();
                onRefresh();
              } catch (e) {
                onNotify(String(e));
              }
            }}
            className="px-3 py-1.5 rounded-lg bg-card border border-border hover:border-error text-muted hover:text-error cursor-pointer"
          >
            {t.queue.clearDone}
          </button>
        </div>
      </div>

      {/* Task List */}
      {visibleTasks.length === 0 ? (
        <div className="py-16 rounded-xl border border-dashed border-border bg-card text-center text-xs text-muted">
          {t.queue.empty}
        </div>
      ) : (
        <div className="space-y-2.5">
          {visibleTasks.map((task) => {
            const statusText = t.queue.status[task.status] || task.status;
            const remainingBytes = Math.max(0, (task.sizeBytes || 0) - (task.downloadedBytes || 0));
            const eta = task.status === "running" ? formatEta(remainingBytes, task.speedBps) : "";
            return (
              <div key={task.id} className="bg-card border border-border rounded-xl p-3.5 space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="px-1.5 py-0.5 rounded bg-secondary font-bold shrink-0">
                      {task.platform}
                    </span>
                    <span className="font-medium truncate">{task.title}</span>
                    <span className="hidden sm:inline text-muted shrink-0">· {task.engine}</span>
                  </div>
                  <div className="flex items-center gap-2 font-mono tabular-nums shrink-0">
                    <span
                      className={
                        task.status === "done"
                          ? "text-success"
                          : task.status === "error"
                          ? "text-error"
                          : "text-muted"
                      }
                    >
                      {task.status === "running" ? formatSpeed(task.speedBps) : statusText}
                    </span>
                    <span className="text-muted">
                      {task.status === "running" && task.sizeBytes > 0
                        ? `${formatBytes(task.downloadedBytes)} / ${formatBytes(task.sizeBytes)} (${task.progress.toFixed(0)}%)${eta ? ` · ${eta}` : ""}`
                        : task.sizeBytes > 0
                        ? formatBytes(task.sizeBytes)
                        : `${task.progress.toFixed(0)}%`}
                    </span>

                    {task.status === "running" && task.isLivestream && (
                      <button
                        onClick={() =>
                          api
                            .stopLivestreamTask(task.id)
                            .then(onRefresh)
                            .catch((e) => onNotify(String(e)))
                        }
                        className="px-2 py-1 rounded bg-warning/15 text-warning border border-warning/40 hover:bg-warning/25 cursor-pointer flex items-center gap-1 font-sans"
                      >
                        <Square className="w-3 h-3" />
                        <span>{t.queue.stopLive}</span>
                      </button>
                    )}

                    {task.status === "running" && !task.isLivestream && (
                      <button
                        onClick={() =>
                          api
                            .pauseDownloadTask(task.id)
                            .then(onRefresh)
                            .catch((e) => onNotify(String(e)))
                        }
                        className="p-1.5 rounded bg-secondary border border-border hover:border-primary cursor-pointer"
                        title={t.queue.pause}
                      >
                        <Pause className="w-3.5 h-3.5" />
                      </button>
                    )}

                    {(task.status === "paused" || task.status === "error" || task.status === "canceled") && (
                      <button
                        onClick={() =>
                          api
                            .resumeDownloadTask(task.id)
                            .then(onRefresh)
                            .catch((e) => onNotify(String(e)))
                        }
                        className="p-1.5 rounded bg-secondary border border-border hover:border-primary cursor-pointer"
                        title={task.status === "error" ? t.queue.retry : t.queue.resume}
                      >
                        {task.status === "error" ? (
                          <RotateCcw className="w-3.5 h-3.5" />
                        ) : (
                          <Play className="w-3.5 h-3.5" />
                        )}
                      </button>
                    )}

                    {task.status === "done" && (
                      <button
                        onClick={() => handleOpenFolder(task.outputPath)}
                        className="px-2 py-1 rounded bg-secondary border border-border hover:border-primary cursor-pointer flex items-center gap-1 font-sans"
                      >
                        <FolderOpen className="w-3.5 h-3.5" />
                        <span>{t.queue.openFolder}</span>
                      </button>
                    )}

                    <button
                      onClick={() =>
                        api
                          .deleteDownloadTask(task.id)
                          .then(onRefresh)
                          .catch((e) => onNotify(String(e)))
                      }
                      className="p-1.5 rounded bg-secondary border border-border hover:border-error text-muted hover:text-error cursor-pointer"
                      title={t.queue.delete}
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>

                <div className="w-full h-1.5 rounded-full bg-bg overflow-hidden">
                  <div
                    className={`h-full rounded-full transition-all duration-300 ${
                      task.status === "done"
                        ? "bg-success"
                        : task.status === "error"
                        ? "bg-error"
                        : "bg-primary"
                    }`}
                    style={{ width: `${Math.min(100, Math.max(0, task.progress))}%` }}
                  />
                </div>

                {task.errorMsg && (
                  <div className="text-[11px] text-error bg-error/10 border border-error/20 rounded-md px-2.5 py-1.5">
                    {task.errorMsg}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
