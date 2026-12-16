/**
 * 传输队列：订阅 `sftp:progress` 事件维护列表，处理取消与清理。
 *
 * 速度不是 Rust 侧给的，而是前端按两次进度回调的字节差 / 时间差估算，
 * 所以只有间隔够长（≥200ms）才更新，避免抖动成乱跳的数字。
 */

import { listen } from "@tauri-apps/api/event";
import { transferCancel } from "../api/sftp";
import type { TransferProgressEvent, TransferTask } from "../types";
import { pushLog } from "./eventlog";
import { refreshDir } from "./sftp";
import { store } from "./state";
import { forgetTransferRetry } from "./transferRetry";

export function cancelTransfer(tid: string) {
  transferCancel(tid).catch(() => {});
}

export function clearFinished() {
  const kept = store.transfers.filter((t) => t.status === "running");
  forgetTransferRetry(store.transfers.filter((t) => t.status !== "running").map((t) => t.id));
  store.transfers = kept;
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
