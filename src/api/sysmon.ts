/** 资源监控：按需采一次远端指标。 */

import { invoke } from "@tauri-apps/api/core";

import type { SysStats } from "../types";

/** 采一次样。只在资源面板可见期间调用，面板关掉就不再发请求。 */
export const sysmonSnapshot = (id: string) => invoke<SysStats>("sysmon_snapshot", { id });
