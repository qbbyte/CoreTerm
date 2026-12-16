/**
 * 终端会话日志：把输出原样落盘到 `<app_dir>/logs`。
 *
 * 开始记录没有独立命令 —— 文件由 `ssh_connect` / `local_open` 在建立 PTY 时
 * 一并开好，登录 banner 与首个提示符才不会漏；这里只有收尾、统计、清理与查目录。
 */

import { invoke } from "@tauri-apps/api/core";

/** 日志目录占用情况（设置面板展示） */
export interface LogStats {
  count: number;
  bytes: number;
}

/** 结束记录。会话自己退出时后端也会在 `pty:exit` 上兜底收尾。 */
export const sessionLogStop = (id: string) => invoke<void>("session_log_stop", { id });

/** 日志目录，设置面板展示 / 复制用。 */
export const sessionLogsDir = () => invoke<string>("session_logs_dir");

/** 日志目录当前的文件数与总字节数。 */
export const sessionLogsStats = () => invoke<LogStats>("session_logs_stats");

/** 按「最多保留 keep 份」清理旧日志（keep = 0 不限制），返回删掉的份数。 */
export const sessionLogsPrune = (keep: number) => invoke<number>("session_logs_prune", { keep });

/** 清空历史日志（正在录制的除外），返回删掉的份数。 */
export const sessionLogsClear = () => invoke<number>("session_logs_clear");

/** 在系统文件管理器里打开日志目录。 */
export const sessionLogsOpen = () => invoke<void>("session_logs_open");
