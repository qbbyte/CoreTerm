/**
 * 自动会话日志：连上就把终端输出原样落盘。
 *
 * 真正写文件在 Rust 侧（接在 `pty:data` 通道上，SSH 与本地终端共用），
 * 这里只做两件事：连接前算出「这次要不要记、文件叫什么」，连接后把返回的
 * 路径记进 store 供界面显示「录制中」。日志是旁路功能：开不起来、写不进去
 * 都只写一条事件日志，绝不影响连接本身。
 */

import { sessionLogStop, sessionLogsClear, sessionLogsPrune } from "../api/sessionlog";
import type { SessionMeta } from "../types";
import { pushLog } from "./eventlog";
import { store } from "./state";

/** 会话实际是否记录：会话没表态（老数据）就跟随设置里的默认值 */
export function autoLogEnabled(meta: SessionMeta | undefined): boolean {
  return meta?.autoLog ?? store.ui.autoLogDefault;
}

/** 日志文件名主干：会话名 + 本地时间戳（目录与扩展名由后端补） */
export function logFileName(meta: SessionMeta | undefined, at = new Date()): string {
  const p = (n: number) => String(n).padStart(2, "0");
  const stamp =
    `${at.getFullYear()}${p(at.getMonth() + 1)}${p(at.getDate())}` +
    `-${p(at.getHours())}${p(at.getMinutes())}${p(at.getSeconds())}`;
  return `${meta?.name || "session"}-${stamp}`;
}

/** 连接前调用：这次要记录就返回文件名主干，否则 null（后端据此决定开不开文件） */
export function logNameFor(meta: SessionMeta | undefined): string | null {
  return autoLogEnabled(meta) ? logFileName(meta) : null;
}

/**
 * 连接成功后调用：把后端返回的日志路径记进 store。
 *
 * 开了记录却没拿到路径 = 文件没建起来（目录没权限、磁盘满），
 * 这种情况只在事件日志里提一句，不弹窗打断已经连好的会话。
 */
export function attachSessionLog(
  sessionId: string,
  path: string | null | undefined,
  meta: SessionMeta | undefined
) {
  if (path) {
    store.logs[sessionId] = path;
    pushLog("info", "会话日志", `${meta?.name ?? "会话"} 开始记录：${path}`);
    // 新文件刚建好，顺手按保留策略收一次旧日志：不在这次连接之外单设定时器
    void pruneSessionLogs();
    return;
  }
  if (autoLogEnabled(meta)) {
    pushLog("warn", "会话日志", `无法为 ${meta?.name ?? "会话"} 创建日志文件`);
  }
}

/**
 * 会话结束（断开、shell 退出、标签关闭）时调用。
 *
 * 后端在 `pty:exit` 上也会兜底封口，这里补一次是为了让界面上的「录制中」
 * 立刻消失；重复调用没有副作用。
 */
export function stopSessionLog(sessionId: string) {
  if (!sessionId) return;
  delete store.logs[sessionId];
  void sessionLogStop(sessionId).catch(() => {});
}

/**
 * 按保留份数清理旧日志，返回删掉的份数。
 *
 * 调用时机：应用启动、每次新建日志文件之后、用户在设置里调小上限。
 * 失败（目录不可写等）吞掉当作 0：清理是维护动作，不该弹窗打断当前操作。
 */
export async function pruneSessionLogs(keep = store.ui.logKeep): Promise<number> {
  if (!Number.isInteger(keep) || keep <= 0) return 0;
  try {
    return await sessionLogsPrune(keep);
  } catch {
    return 0;
  }
}

/** 清空历史日志（正在录制的除外），返回删掉的份数。 */
export async function clearSessionLogs(): Promise<number> {
  try {
    return await sessionLogsClear();
  } catch {
    return 0;
  }
}
