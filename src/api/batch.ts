/**
 * 批量执行命令层封装。
 *
 * 一次调用只管一台主机；并发由 `stores/batch` 控制，前端能逐台落结果。
 */

import { invoke } from "@tauri-apps/api/core";

import type { ConnectOptions, ExecOutput } from "../types";

/** 在单台主机上跑一条命令（不建终端、不进会话表，用完即断） */
export const batchExec = (opts: ConnectOptions, command: string, timeoutSecs: number) =>
  invoke<ExecOutput>("batch_exec", { opts, command, timeoutSecs });
