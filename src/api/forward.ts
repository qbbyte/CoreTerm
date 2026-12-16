/** 端口转发命令：本地转发 -L 与动态转发 -D。 */

import { invoke } from "@tauri-apps/api/core";

import type { ForwardRule } from "../types";

/** 开始一条转发，返回补全了 id 的规则。 */
export const forwardStart = (id: string, rule: ForwardRule) =>
  invoke<ForwardRule>("forward_start", { id, rule });

export const forwardStop = (forwardId: string) => invoke<void>("forward_stop", { forwardId });

export const forwardList = (id: string) => invoke<ForwardRule[]>("forward_list", { id });
