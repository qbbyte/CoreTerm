/** 防火墙：读一次远端状态与规则。只读，改规则不在这里。 */

import { invoke } from "@tauri-apps/api/core";

import type { FirewallStatus } from "../types";

/**
 * 探一次防火墙。只在工具面板可见时调用。
 *
 * `sudoPassword` 带了就以 root 跑同一段只读脚本；不带就按登录用户跑，
 * 结果里 `needRoot` 会照实置位。
 */
export const firewallStatus = (id: string, sudoPassword?: string) =>
  invoke<FirewallStatus>("firewall_status", { id, sudoPassword });
