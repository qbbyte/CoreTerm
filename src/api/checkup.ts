/** 体检：一条命令采四项（失败的服务 / 待重启 / 最满的分区 / 时间同步）。只读。 */

import { invoke } from "@tauri-apps/api/core";

import type { Checkup } from "../types";

export const checkupScan = (id: string) => invoke<Checkup>("checkup_scan", { id });
