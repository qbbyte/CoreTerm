/**
 * 传输队列的持久化与用户操作：发起登记、进度合并、暂停/继续、重试/恢复、清理。
 *
 * 单独成模块，不 import `transfer.ts` / `sftp.ts`：
 * - `sftp.ts` 发起传输后调 `recordStartedTransfers` 登记原始路径与会话；
 * - `transfer.ts` 收到后端进度事件后调 `applyTransferProgress` 合并状态；
 * 两边都只依赖这里，避免 store 之间循环 import。
 */

import {
  sftpDownload,
  sftpUpload,
  transferCancel,
  transferPause,
  transferSetTaskLimit,
} from "../api/sftp";
import type { FailedFile, TransferDirection, TransferProgressEvent, TransferTask } from "../types";
import { errText } from "../utils/error";
import { canRetryTask, moveBefore, pairTransferSources } from "../utils/transfer";
import { pushLog } from "./eventlog";
import { writeTransfers } from "./persist";
import { store } from "./state";

/** 进度事件很密集：运行中最多每 500 ms 落一次盘，状态变化立即写 */
let persistTimer: number | null = null;

function schedulePersist() {
  if (persistTimer !== null) return;
  persistTimer = window.setTimeout(() => {
    persistTimer = null;
    writeTransfers(store.transfers);
  }, 500);
}

export function persistTransfersNow() {
  if (persistTimer !== null) {
    window.clearTimeout(persistTimer);
    persistTimer = null;
  }
  writeTransfers(store.transfers);
}

function baseName(p: string): string {
  return p.split(/[\\/]/).filter(Boolean).pop() ?? p;
}

/** 稳定的会话标识：标签 id 即会话配置 id（分屏也能从 conns 找到同一条连接） */
export function currentSessionKey(): string {
  return store.activeTab || "";
}

function sessionNameOf(id: string): string {
  if (!id) return "";
  return (
    store.sessions.find((s) => s.id === id)?.name ||
    store.adhocSessions.find((s) => s.id === id)?.name ||
    store.tabs.find((t) => t.id === id)?.name ||
    id
  );
}

function sessionBackendId(sessionKey: string): string {
  if (!sessionKey) return "";
  return store.conns[sessionKey]?.sessionId ?? "";
}

/**
 * 后端接受一批传输后立即登记每个 tid 的原始请求。
 *
 * 进度事件可能比 invoke 的返回值更早到达，此时队列里已经有一条没有来源的任务；
 * 这里按 tid 合并元数据而不是再插一条。
 */
export function recordStartedTransfers(
  sessionKey: string,
  dir: TransferDirection,
  sources: string[],
  target: string,
  tids: string[]
) {
  const sessionName = sessionNameOf(sessionKey);
  for (const { tid, source } of pairTransferSources(sources, tids)) {
    const existing = store.transfers.find((t) => t.id === tid);
    if (existing) {
      existing.source = source;
      existing.sessionId = sessionKey;
      existing.sessionName = sessionName;
      if (!existing.name) existing.name = baseName(source);
    } else {
      store.transfers.unshift({
        id: tid,
        name: baseName(source),
        dir,
        target,
        size: 0,
        transferred: 0,
        files: 1,
        doneFiles: 0,
        speed: 0,
        status: "running",
        limit: 0,
        source,
        sessionId: sessionKey,
        sessionName,
        createdAt: Date.now(),
      });
    }
  }
  persistTransfersNow();
}

/**
 * 合并一条后端进度事件。保留登记时写入的 source / sessionId 等元数据，
 * 进度快照只覆盖大小、状态与错误。
 */
export function applyTransferProgress(p: TransferProgressEvent, speed: number): TransferTask {
  const i = store.transfers.findIndex((t) => t.id === p.tid);
  const prev = i >= 0 ? store.transfers[i] : undefined;
  const task: TransferTask = {
    id: p.tid,
    name: p.name || prev?.name || "",
    dir: p.dir,
    target: p.target || prev?.target || "",
    size: p.size,
    transferred: p.transferred,
    files: p.files,
    doneFiles: p.doneFiles,
    speed: p.status === "running" ? speed : 0,
    status: p.status,
    error: p.error ?? undefined,
    limit: prev?.limit ?? 0,
    failedFiles: p.failedFiles?.length ? p.failedFiles : undefined,
    source: prev?.source ?? "",
    sessionId: prev?.sessionId ?? "",
    sessionName: prev?.sessionName ?? "",
    createdAt: prev?.createdAt ?? Date.now(),
  };
  if (i >= 0) store.transfers[i] = task;
  else store.transfers.unshift(task);

  if (p.status === "running") schedulePersist();
  else persistTransfersNow();
  return task;
}

export function cancelTransfer(tid: string) {
  transferCancel(tid).catch((e) => {
    pushLog("warn", "传输", `取消失败：${errText(e, "任务可能已结束")}`);
  });
}

/** 暂停：后端在下一个 64 KB 检查点停住，进度事件会推回 paused */
export async function pauseTransfer(tid: string): Promise<void> {
  const t = store.transfers.find((x) => x.id === tid);
  if (!t || t.status !== "running") return;
  try {
    await transferPause(tid, true);
    t.status = "paused";
    t.speed = 0;
    persistTransfersNow();
  } catch (e) {
    pushLog("warn", "传输", `暂停失败：${errText(e, "任务可能已结束")}`);
  }
}

/** 继续本次运行中暂停的任务：原地恢复，不重连也不重算断点 */
export async function resumePausedTransfer(tid: string): Promise<void> {
  const t = store.transfers.find((x) => x.id === tid);
  if (!t || t.status !== "paused") return;
  try {
    await transferPause(tid, false);
    t.status = "running";
    persistTransfersNow();
  } catch (e) {
    pushLog("warn", "传输", `继续失败：${errText(e, "任务可能已结束")}`);
  }
}

export function clearFinished() {
  store.transfers = store.transfers.filter((t) => t.status === "running" || t.status === "paused");
  persistTransfersNow();
}

/** 失败重试 / 重启中断后继续：需要原始路径且原会话当前仍在线 */
export function canRetryTransfer(tid: string): boolean {
  const t = store.transfers.find((x) => x.id === tid);
  if (!t) return false;
  return canRetryTask(t.status, !!t.source);
}

/** 原会话还没连上时给按钮的提示；空串表示可以立即继续 */
export function transferBlockedReason(tid: string): string {
  const t = store.transfers.find((x) => x.id === tid);
  if (!t) return "任务不存在";
  if (!t.source) return "缺少原始路径信息，无法恢复";
  if (!t.sessionId) return "这条任务没有关联会话，无法恢复";
  if (!sessionBackendId(t.sessionId)) {
    const name = t.sessionName || "原会话";
    return `请先连接「${name}」再继续`;
  }
  return "";
}

/** 正在发起重试的 tid，防止启动恢复监听重复触发同一条任务 */
const retryingIds = new Set<string>();

/**
 * 重试失败任务 / 继续上次退出时中断的任务。
 *
 * 按原方向、原来源与目标重新 invoke，并传 `skipCompleted = true`：
 * 单文件从 `.part` 续传，整目录里已完整落盘的文件会被后端直接跳过。
 * 新任务沿用原队列位置与元数据，新 tid 替换旧 tid。
 */
export async function retryTransfer(tid: string): Promise<boolean> {
  if (retryingIds.has(tid)) return false;
  const old = store.transfers.find((x) => x.id === tid);
  if (!old || !canRetryTransfer(tid)) return false;
  const reason = transferBlockedReason(tid);
  if (reason) {
    pushLog("warn", "传输", `无法继续 ${old.name}：${reason}`);
    return false;
  }
  const backendId = sessionBackendId(old.sessionId ?? "");
  const source = old.source ?? "";
  retryingIds.add(tid);
  try {
    const tids =
      old.dir === "up"
        ? await sftpUpload(backendId, [source], old.target, true, store.ui.verifyTransfers, false)
        : await sftpDownload(backendId, [source], old.target, true, store.ui.verifyTransfers);
    const next = tids[0];
    if (!next) throw new Error("后端没有返回任务 id");

    // 新 tid 的进度事件可能已经先到，合并后再替换旧行，避免出现两条重复任务
    const early = store.transfers.find((x) => x.id === next);
    store.transfers = store.transfers.filter((x) => x.id !== tid && x.id !== next);
    const merged: TransferTask = early
      ? {
          ...early,
          name: old.name,
          dir: old.dir,
          target: old.target,
          status:
            early.status === "done" || early.status === "failed" || early.status === "cancelled"
              ? early.status
              : "running",
          error: early.status === "failed" ? early.error : undefined,
        }
      : {
          ...old,
          id: next,
          status: "running",
          speed: 0,
          error: undefined,
        };
    merged.source = source;
    merged.sessionId = old.sessionId;
    merged.sessionName = old.sessionName;
    merged.createdAt = old.createdAt || Date.now();
    merged.limit = old.limit ?? 0;
    merged.failedFiles = early?.failedFiles;
    store.transfers.unshift(merged);
    persistTransfersNow();
    if (merged.limit) {
      void transferSetTaskLimit(next, merged.limit).catch(() => {});
    }
    return true;
  } catch (e) {
    const msg = errText(e, "无法发起重试");
    pushLog("error", "传输", `重试失败：${msg}`);
    return false;
  } finally {
    retryingIds.delete(tid);
  }
}

/** 调整某个任务自己的限速（0 = 跟随全局）；只对运行中 / 暂停中的任务生效 */
export async function setTaskLimit(tid: string, bytesPerSec: number): Promise<void> {
  const t = store.transfers.find((x) => x.id === tid);
  if (!t || (t.status !== "running" && t.status !== "paused")) return;
  t.limit = bytesPerSec;
  persistTransfersNow();
  try {
    await transferSetTaskLimit(tid, bytesPerSec);
  } catch (e) {
    pushLog("warn", "传输", `设置任务限速失败：${errText(e, "任务可能已结束")}`);
  }
}

/** 拖动排序：把 fromId 移到 toId 前面，顺序立即落盘 */
export function moveTransfer(fromId: string, toId: string): void {
  if (fromId === toId) return;
  const next = moveBefore(store.transfers, fromId, toId);
  if (next === store.transfers) return;
  store.transfers = next;
  persistTransfersNow();
}

/**
 * 单独重试目录任务里失败的一个文件：按原会话重新发起一条单文件任务。
 * 原会话当前离线或缺少来源信息时返回 false。
 */
export async function retryFailedFile(tid: string, file: FailedFile): Promise<boolean> {
  const task = store.transfers.find((x) => x.id === tid);
  if (!task) return false;
  const reason = transferBlockedReason(tid);
  if (reason) {
    pushLog("warn", "传输", `无法重试 ${file.name}：${reason}`);
    return false;
  }
  const backendId = sessionBackendId(task.sessionId ?? "");
  try {
    const tids =
      task.dir === "up"
        ? await sftpUpload(
            backendId,
            [file.source],
            file.targetDir,
            true,
            store.ui.verifyTransfers,
            false
          )
        : await sftpDownload(
            backendId,
            [file.source],
            file.targetDir,
            true,
            store.ui.verifyTransfers
          );
    if (!task.sessionId) return false;
    recordStartedTransfers(task.sessionId, task.dir, [file.source], file.targetDir, tids);
    const started = store.transfers.find((x) => x.id === tids[0]);
    if (started && task.sessionName) started.sessionName = task.sessionName;
    persistTransfersNow();
    return tids.length > 0;
  } catch (e) {
    pushLog("error", "传输", `重试 ${file.name} 失败：${errText(e, "无法发起重试")}`);
    return false;
  }
}

/** 手动「全部继续」：把当前能恢复的失败 / 取消 / 中断任务依次重新发起 */
export async function resumeAllTransfers(): Promise<number> {
  const candidates = store.transfers.filter(
    (t) => canRetryTask(t.status, !!t.source) && !transferBlockedReason(t.id)
  );
  let resumed = 0;
  for (const t of candidates) {
    if (await retryTransfer(t.id)) resumed += 1;
  }
  return resumed;
}

/** 只重试失败任务；失败筛选页里的一键重试走这里，不碰已取消 / 已中断任务 */
export async function retryFailedTransfers(): Promise<number> {
  const candidates = store.transfers.filter((t) => t.status === "failed" && !!t.source);
  let resumed = 0;
  for (const t of candidates) {
    if (await retryTransfer(t.id)) resumed += 1;
  }
  return resumed;
}

/** 全部暂停：把所有运行中的任务在下一个检查点停住，返回尝试暂停的条数 */
export async function pauseAllTransfers(): Promise<number> {
  const running = store.transfers.filter((t) => t.status === "running");
  await Promise.all(running.map((t) => pauseTransfer(t.id)));
  return running.length;
}

/**
 * 启动自动恢复：工作区恢复把能自认证的会话重新连上后，自动续传上次未完成的任务。
 * 只处理 interrupted；连接由 App 监听 store.conns 变化时触发。
 */
export function autoResumeTransfers(): number {
  let started = 0;
  for (const t of [...store.transfers]) {
    if (t.status !== "interrupted" || !t.source) continue;
    if (transferBlockedReason(t.id)) continue;
    if (retryingIds.has(t.id)) continue;
    void retryTransfer(t.id);
    started += 1;
  }
  return started;
}
