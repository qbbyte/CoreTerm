/** SFTP 目录操作与传输命令。 */

import { invoke } from "@tauri-apps/api/core";

import type { FileChunk, RemoteAttrs, RemoteEntry, SftpStatus } from "../types";

export const sftpStatus = (id: string) => invoke<SftpStatus>("sftp_status", { id });

export const sftpList = (id: string, path: string) =>
  invoke<RemoteEntry[]>("sftp_list", { id, path });

export const sftpMkdir = (id: string, path: string) => invoke<void>("sftp_mkdir", { id, path });

export const sftpRename = (id: string, from: string, to: string) =>
  invoke<void>("sftp_rename", { id, from, to });

export const sftpRemove = (id: string, path: string, dir: boolean) =>
  invoke<void>("sftp_remove", { id, path, dir });

/**
 * 读取远端文本文件的一块，首块 offset 传 0，之后按返回的 next 继续。
 * `encoding` 首块传 null（由后端探测），后续带上探测结果，保证整份文件解码一致。
 */
export const sftpReadText = (
  id: string,
  path: string,
  offset: number,
  encoding: string | null = null
) => invoke<FileChunk>("sftp_read_text", { id, path, offset, encoding });

/** 上传前探测同名文件，返回会被覆盖的文件名。 */
export const sftpCheckConflict = (id: string, localPaths: string[], remoteDir: string) =>
  invoke<string[]>("sftp_check_conflict", { id, localPaths, remoteDir });

export const sftpUpload = (id: string, localPaths: string[], remoteDir: string) =>
  invoke<string[]>("sftp_upload", { id, localPaths, remoteDir });

export const sftpDownload = (id: string, remotePaths: string[], localDir: string) =>
  invoke<string[]>("sftp_download", { id, remotePaths, localDir });

export const transferCancel = (tid: string) => invoke<void>("transfer_cancel", { tid });

/** 用本机编辑器打开远端文件：先落到临时目录，返回本地绝对路径。 */
export const sftpFetchForEdit = (id: string, path: string) =>
  invoke<string>("sftp_fetch_for_edit", { id, path });

/** 外部编辑器里的改动回传远端（临时文件 + 原子替换）。 */
export const sftpPushFromEdit = (id: string, path: string, localPath: string) =>
  invoke<void>("sftp_push_from_edit", { id, path, localPath });

/** 权限对话框用：读远端属性（mode 已去掉文件类型位，只留低 12 位）。 */
export const sftpAttrs = (id: string, path: string) =>
  invoke<RemoteAttrs>("sftp_attrs", { id, path });

/** 改权限 / 属主，传 null 的项不动。返回改完后的回读属性。 */
export const sftpSetAttrs = (
  id: string,
  path: string,
  mode: number | null,
  uid: number | null,
  gid: number | null
) => invoke<RemoteAttrs>("sftp_set_attrs", { id, path, mode, uid, gid });
