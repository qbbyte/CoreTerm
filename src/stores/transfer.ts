/**
 * 传输队列：订阅 `sftp:progress` 事件维护列表，处理取消与清理。
 *
 * 速度不是 Rust 侧给的，而是前端按两次进度回调的字节差 / 时间差估算，
 * 所以只有间隔够长（≥200ms）才更新，避免抖动成乱跳的数字。
 */

import { reactive } from "vue";
import { listen } from "@tauri-apps/api/event";
import { sftpDownload, sftpUpload, transferCancel } from "../api/sftp";
import type { TransferDirection, TransferProgressEvent, TransferTask } from "../types";
import { errText } from "../utils/error";
import { pushLog } from "./eventlog";
import { refreshDir } from "./sftp";
import { store } from "./state";

/**
 * 每个传输任务（单个顶层文件 / 目录）对应的原始请求，失败重试时按它重发。
 * 只活在本次运行里：任务队列本身也不落盘，重启后列表是空的。
 */
interface TransferRetryInfo {
  sessionId: string;
  dir: TransferDirection;
  /** 上传是本地绝对路径，下载是远端绝对路径 */
  source: string;
  /** 上传是远端目录，下载是本地目录 */
  target: string;
}

// 用响应式 Map：invoke 返回 tid 可能晚于第一条进度/失败事件，登记后界面要能立刻出现重试按钮
const retryInfo = reactive(new Map<string, TransferRetryInfo>());

/** 发起一批传输后登记每个 tid 的来源，供后续失败重试 */
export function trackTransfers(
  sessionId: string,
  dir: TransferDirection,
  sources: string[],
  target: string,
  tids: string[]
) {
  tids.forEach((tid, i) => {
    const source = sources[i];
    if (source) retryInfo.set(tid, { sessionId, dir, source, target });
  });
}

export function canRetryTransfer(tid: string): boolean {
  return retryInfo.has(tid) && !!store.transfers.find((t) => t.id === tid && t.status === "failed");
}

export function cancelTransfer(tid: string) {
  transferCancel(tid).catch(() => {});
}

export function clearFinished() {
  const kept = store.transfers.filter((t) => t.status === "running");
  for (const t of store.transfers) {
    if (t.status !== "running") retryInfo.delete(t.id);
  }
  store.transfers = kept;
}

/**
 * 重试一条失败的传输：按原会话、原方向、原来源与目标重新发起。
 *
 * 后端对单文件走断点续传（.coreterm-part + 原子替换），重试会从上次的偏移接着写；
 * 目录会重新遍历，已完整替换的文件会从头再传一遍，结果仍然正确。
 */
export async function retryTransfer(tid: string): Promise<boolean> {
  const info = retryInfo.get(tid);
  if (!info) {
    pushLog("warn", "传输", "无法重试：找不到这条任务的原始参数（应用重启后不支持重试）");
    return false;
  }
  // 原连接已经断开（关标签、手动断开、网络掉线）时重发只会立刻失败，不如直接说清楚
  const alive = Object.values(store.conns).some((c) => c.sessionId === info.sessionId);
  if (!alive) {
    pushLog("warn", "传输", "无法重试：原连接已断开，请重新连接后再发起传输");
    return false;
  }
  try {
    const tids =
      info.dir === "up"
        ? await sftpUpload(info.sessionId, [info.source], info.target)
        : await sftpDownload(info.sessionId, [info.source], info.target);
    const next = tids[0];
    if (next) retryInfo.set(next, info);
    retryInfo.delete(tid);
    store.transfers = store.transfers.filter((t) => t.id !== tid);
    return true;
  } catch (e) {
    pushLog("error", "传输", `重试失败：${errText(e, "无法发起重试")}`);
    return false;
  }
}

const speedTrack = new Map<string, { t: number; bytes: number; speed: number }>();

export async function initTransferEvents() {
  try {
    await listen<TransferProgressEvent>("sftp:progress", (e) => {
      const p = e.payload;
      const now = performance.now();
      const prev = speedTrack.get(p.tid);
      let speed = prev?.speed ?? 0;
      if (prev) {
        const dt = (now - prev.t) / 1000;
        if (dt >= 0.2) {
          speed = Math.max(0, Math.round((p.transferred - prev.bytes) / dt));
          speedTrack.set(p.tid, { t: now, bytes: p.transferred, speed });
        }
      } else {
        speedTrack.set(p.tid, { t: now, bytes: p.transferred, speed: 0 });
      }

      const task: TransferTask = {
        id: p.tid,
        name: p.name,
        dir: p.dir,
        target: p.target,
        size: p.size,
        transferred: p.transferred,
        files: p.files,
        doneFiles: p.doneFiles,
        speed: p.status === "running" ? speed : 0,
        status: p.status,
        error: p.error ?? undefined,
      };

      const i = store.transfers.findIndex((t) => t.id === p.tid);
      if (i >= 0) store.transfers[i] = task;
      else store.transfers.unshift(task);

      if (p.status !== "running") {
        speedTrack.delete(p.tid);
        if (p.status === "done") {
          refreshDir();
          pushLog("info", "传输", `完成 ${task.name}`);
        } else if (p.status === "failed") {
          pushLog("error", "传输", `失败 ${task.name}${task.error ? ` · ${task.error}` : ""}`);
        }
      }
    });
  } catch {
    // 纯浏览器预览下没有 Tauri 事件系统，忽略
  }
}
