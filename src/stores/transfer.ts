/**
 * 传输进度事件订阅：把后端 `sftp:progress` 合并进队列，并维护速度估算。
 *
 * 队列持久化、暂停/继续、重试/恢复在 `transferQueue.ts`，这里只负责事件入口。
 * 速度不是 Rust 侧给的，而是前端按两次进度回调的字节差 / 时间差估算，
 * 所以只有间隔够长（≥200ms）才更新，避免抖动成乱跳的数字。
 */

import { listen } from "@tauri-apps/api/event";
import { notifyTransfer } from "../api/desktop";
import type { TransferTask, TransferProgressEvent } from "../types";
import { shouldNotifyTask, transferNotice } from "../utils/transfer";
import { pushLog } from "./eventlog";
import { refreshDir } from "./sftp";
import { store } from "./state";
import { applyTransferProgress } from "./transferQueue";

const speedTrack = new Map<string, { t: number; bytes: number; speed: number }>();

/** 结束态任务按需弹系统通知；用户在设置里关掉后完全不打扰 */
function maybeNotify(task: TransferTask) {
  if (!store.ui.notifyTransfers || !shouldNotifyTask(task)) return;
  const notice = transferNotice(task);
  if (!notice) return;
  void notifyTransfer(notice.title, notice.body).catch(() => {});
}

export async function initTransferEvents() {
  try {
    await listen<TransferProgressEvent>("sftp:progress", (e) => {
      const p = e.payload;
      const now = performance.now();
      let speed = 0;

      if (p.status === "running") {
        const prev = speedTrack.get(p.tid);
        if (prev) {
          const dt = (now - prev.t) / 1000;
          speed = prev.speed;
          if (dt >= 0.2) {
            speed = Math.max(0, Math.round((p.transferred - prev.bytes) / dt));
            speedTrack.set(p.tid, { t: now, bytes: p.transferred, speed });
          }
        } else {
          speedTrack.set(p.tid, { t: now, bytes: p.transferred, speed: 0 });
        }
      } else {
        // 暂停 / 结束 / 失败后清掉测速基准，恢复或重试时从当前偏移重新起算
        speedTrack.delete(p.tid);
      }

      const task = applyTransferProgress(p, speed);

      if (p.status === "done") {
        refreshDir();
        pushLog("info", "传输", `完成 ${task.name}`);
        maybeNotify(task);
      } else if (p.status === "failed") {
        pushLog("error", "传输", `失败 ${task.name}${task.error ? ` · ${task.error}` : ""}`);
        maybeNotify(task);
      } else if (p.status === "cancelled") {
        pushLog("info", "传输", `已取消 ${task.name}`);
      }
    });
  } catch {
    // 纯浏览器预览下没有 Tauri 事件系统，忽略
  }
}
