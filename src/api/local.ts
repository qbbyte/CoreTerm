/** 本地文件系统查询（拖拽上传时取真实文件名与大小）。 */

import { invoke } from "@tauri-apps/api/core";

import type { LocalEntry, LocalFileInfo } from "../types";

export const localStat = (paths: string[]) => invoke<LocalFileInfo[]>("local_stat", { paths });

/** 列出本地目录，供 SFTP 双栏的「本机」侧浏览。 */
export const localListDir = (path: string) => invoke<LocalEntry[]>("local_list_dir", { path });

/** 导出终端日志：路径来自系统保存对话框，必须是绝对路径。 */
export const localWriteText = (path: string, text: string) =>
  invoke<void>("local_write_text", { path, text });

/** 导入会话包：同样是绝对路径，最大 4 MB。 */
export const localReadText = (path: string) => invoke<string>("local_read_text", { path });
