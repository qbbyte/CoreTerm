/**
 * 传输队列的展示计算。
 *
 * 抽成纯函数是为了能单测：进度条和状态标签在抽屉里被反复重算，
 * 边界（0 字节、传完但字节数没对齐、失败态）出错的代价是进度条看起来"卡住"。
 */

import type { TransferTask } from "../types";
import { humanBytes } from "./bytes";

type PctInput = Pick<TransferTask, "size" | "transferred" | "status">;

/**
 * 进度百分比。
 *
 * - 已完成的直接给 100：远端报的 size 有时比实际写入的字节数大，
 *   按比例算会永远停在 99%，看着像卡死
 * - size 为 0（服务端没给大小）时不假装有进度，返回 0
 */
export function pctOf(t: PctInput): number {
  if (t.status === "done") return 100;
  if (!t.size) return 0;
  return Math.min(100, Math.round((t.transferred / t.size) * 100));
}

/** 结束态的中文标签；进行中不显示标签，返回空串 */
export function labelOf(status: string): string {
  if (status === "done") return "完成";
  if (status === "failed") return "失败";
  if (status === "cancelled") return "已取消";
  if (status === "paused") return "已暂停";
  if (status === "interrupted") return "已中断";
  return "";
}

/** 失败、用户取消或上次退出中断，且手里有原始路径信息的任务才显示重试 / 继续 */
export function canRetryTask(status: string, hasInfo: boolean): boolean {
  return hasInfo && (status === "failed" || status === "cancelled" || status === "interrupted");
}

/** 把 fromId 移到 toId 前面；任一项不存在或相同则原样返回。 */
export function moveBefore<T extends { id: string }>(list: T[], fromId: string, toId: string): T[] {
  const from = list.findIndex((x) => x.id === fromId);
  const to = list.findIndex((x) => x.id === toId);
  if (from < 0 || to < 0 || from === to) return list;
  const next = [...list];
  const [item] = next.splice(from, 1);
  next.splice(from < to ? to - 1 : to, 0, item);
  return next;
}

/** 运行中任务的预计剩余时间；暂停、未知总量或测速为 0 时返回空串 */
export function etaOf(t: Pick<TransferTask, "status" | "size" | "transferred" | "speed">): string {
  if (t.status !== "running" || !(t.speed > 0) || t.size <= t.transferred) return "";
  const total = Math.ceil((t.size - t.transferred) / t.speed);
  if (total >= 100 * 3600) return "剩余 99h+";
  const p = (n: number) => String(n).padStart(2, "0");
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h > 0 ? `剩余 ${h}:${p(m)}:${p(s)}` : `剩余 ${p(m)}:${p(s)}`;
}

/** 目录任务、大文件或失败任务才值得弹系统通知，零碎小文件不打扰 */
const NOTIFY_MIN_BYTES = 16 * 1024 * 1024;

export function shouldNotifyTask(t: Pick<TransferTask, "status" | "files" | "size">): boolean {
  if (t.status === "failed") return true;
  if (t.status !== "done") return false;
  return t.files > 1 || t.size >= NOTIFY_MIN_BYTES;
}

/** 系统通知的标题与正文；非结束态返回 null */
export function transferNotice(t: TransferTask): { title: string; body: string } | null {
  if (t.status === "done") {
    const detail =
      t.files > 1
        ? `${Math.min(t.doneFiles || t.files, t.files)} 个文件 · ${humanBytes(t.size)}`
        : humanBytes(t.size);
    return { title: "传输完成", body: `${t.name} · ${detail}` };
  }
  if (t.status === "failed") {
    return { title: "传输失败", body: `${t.name}${t.error ? ` · ${t.error}` : ""}` };
  }
  return null;
}

/**
 * 后端按来源顺序返回任务 id，这里按同一下标配对；
 * 数量对不上（或来源为空）的项直接跳过，宁可少一条可重试也不张冠李戴。
 */
export function pairTransferSources(
  sources: string[],
  tids: string[]
): { tid: string; source: string }[] {
  const out: { tid: string; source: string }[] = [];
  const n = Math.min(sources.length, tids.length);
  for (let i = 0; i < n; i++) {
    const source = sources[i];
    const tid = tids[i];
    if (source && tid) out.push({ tid, source });
  }
  return out;
}
