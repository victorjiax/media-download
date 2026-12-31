import { FolderOpen, Pause, Play, RotateCcw, Square, Trash2 } from "lucide-react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import type { Dict } from "../i18n";
import { api, formatBytes, formatSpeed, isTauriRuntime } from "../lib/api";
import type { DownloadTaskRecord } from "../types";

interface Props {
  t: Dict;
  tasks: DownloadTaskRecord[];
  onRefresh: () => void;
  onNotify: (msg: string) => void;
}

export function QueuePage({ t, tasks, onRefresh, onNotify }: Props) {
  const running = tasks.filter((x) => x.status === "running");
  const doneCount = tasks.filter((x) => x.status === "done").length;
  const errCount = tasks.filter((x) => x.status === "error").length;
  const totalSpeed = running.reduce((acc, x) => acc + (x.speedBps || 0), 0);

  const handleOpenFolder = async (filePath: string) => {
    if (!isTauriRuntime() || !filePath) return;
    try {
      await revealItemInDir(filePath);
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
          <div className="text-xl font-bold font-mono tabular-nums mt-1 text-error">{errCount}</div>
        </div>
      </div>

      {/* Controls */}
      <div className="flex flex-wrap items-center justify-end gap-2 text-xs">
        <button
          onClick={async () => {
            for (const x of tasks.filter((k) => k.status === "paused" || k.status === "error")) {
              await api.resumeDownloadTask(x.id);
            }
            onRefresh();
          }}
          className="px-3 py-1.5 rounded-lg bg-card border border-border hover:border-primary cursor-pointer"
        >
          {t.queue.resumeAll}
        </button>
        <button
          onClick={async () => {
            for (const x of running) {
              await api.pauseDownloadTask(x.id);
            }
            onRefresh();
          }}
          className="px-3 py-1.5 rounded-lg bg-card border border-border hover:border-primary cursor-pointer"
        >
          {t.queue.pauseAll}
        </button>
        <button
          onClick={async () => {
            await api.clearCompletedTasks();
            onRefresh();
          }}
          className="px-3 py-1.5 rounded-lg bg-card border border-border hover:border-error text-muted hover:text-error cursor-pointer"
        >
          {t.queue.clearDone}
        </button>
      </div>

      {/* Task List */}
      {tasks.length === 0 ? (
        <div className="py-16 rounded-xl border border-dashed border-border bg-card text-center text-xs text-muted">
          {t.queue.empty}
        </div>
      ) : (
        <div className="space-y-2.5">
          {tasks.map((task) => {
            const statusText = t.queue.status[task.status] || task.status;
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
                      {task.sizeBytes > 0 ? formatBytes(task.sizeBytes) : `${task.progress.toFixed(0)}%`}
                    </span>

                    {task.status === "running" && task.isLivestream && (
                      <button
                        onClick={() => api.stopLivestreamTask(task.id).then(onRefresh)}
                        className="px-2 py-1 rounded bg-warning/15 text-warning border border-warning/40 hover:bg-warning/25 cursor-pointer flex items-center gap-1 font-sans"
                      >
                        <Square className="w-3 h-3" />
                        <span>{t.queue.stopLive}</span>
                      </button>
                    )}

                    {task.status === "running" && !task.isLivestream && (
                      <button
                        onClick={() => api.pauseDownloadTask(task.id).then(onRefresh)}
                        className="p-1.5 rounded bg-secondary border border-border hover:border-primary cursor-pointer"
                        title={t.queue.pause}
                      >
                        <Pause className="w-3.5 h-3.5" />
                      </button>
                    )}

                    {(task.status === "paused" || task.status === "error" || task.status === "canceled") && (
                      <button
                        onClick={() => api.resumeDownloadTask(task.id).then(onRefresh)}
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
                      onClick={() => api.deleteDownloadTask(task.id).then(onRefresh)}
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
