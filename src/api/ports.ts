/** 端口占用：列出远端正在监听的端口。 */

import { invoke } from "@tauri-apps/api/core";

import type { PortList } from "../types";

/**
 * 扫一次监听端口。只在端口面板可见时调用。
 *
 * `sudoPassword` 带了就以 root 跑（进程名、pid 才看得全）；不带就按登录用户跑，
 * 结果里 `limited` 会置位。
 */
export const portList = (id: string, sudoPassword?: string) =>
  invoke<PortList>("port_list", { id, sudoPassword });
