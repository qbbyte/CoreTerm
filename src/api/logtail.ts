/** 服务器日志跟读：开 / 停一条远端 `tail -F` 或 `journalctl -f`。 */

import { invoke } from "@tauri-apps/api/core";

import type { LogTailMode } from "../stores/logtail";

/** 开始跟读。远端输出走 `log:data` 事件，这里只负责下发命令。 */
export const logTailStart = (id: string, target: string, mode: LogTailMode, lines: number) =>
  invoke<void>("log_tail_start", { id, target, mode, lines });

/** 停止跟读。 */
export const logTailStop = (id: string) => invoke<void>("log_tail_stop", { id });
