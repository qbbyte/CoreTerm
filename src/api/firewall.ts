/** 防火墙：读一次远端状态与规则。只读，改规则不在这里。 */

import { invoke } from "@tauri-apps/api/core";

import type { FirewallStatus } from "../types";

/** 探一次防火墙。只在工具面板可见时调用。 */
export const firewallStatus = (id: string) => invoke<FirewallStatus>("firewall_status", { id });
