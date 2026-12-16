/**
 * 传输失败重试：记住每个任务（单个顶层文件 / 目录）的原始请求，失败后按它重发。
 *
 * 单独成模块而不是放进 transfer.ts / sftp.ts：sftp.ts 发起传输后要登记重试信息，
 * transfer.ts 清理队列时要删除，两边都只依赖这里，避免两个 store 互相 import。
 */

import { reactive } from "vue";

import { sftpDownload, sftpUpload } from "../api/sftp";
import type { TransferDirection } from "../types";
import { errText } from "../utils/error";
import { canRetryTask, pairTransferSources } from "../utils/transfer";
import { pushLog } from "./eventlog";
import { store } from "./state";

/**
 * 每个传输任务对应的原始请求。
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
  for (const { tid, source } of pairTransferSources(sources, tids)) {
    retryInfo.set(tid, { sessionId, dir, source, target });
  }
}

export function canRetryTransfer(tid: string): boolean {
  const status = store.transfers.find((t) => t.id === tid)?.status ?? "";
  return canRetryTask(status, retryInfo.has(tid));
}

/** 丢弃若干任务的重试信息（清空已完成 / 重试成功后） */
export function forgetTransferRetry(tids: string[]) {
  for (const tid of tids) retryInfo.delete(tid);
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
