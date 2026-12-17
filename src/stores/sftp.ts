/**
 * 远端目录浏览与上传下载发起。
 *
 * 所有目录内容都来自 Rust 侧的 sftp_list 结果，前端不缓存、不推测。
 * 传输进度不在这里：它由事件驱动，见 `transfer.ts`。
 */

import { open } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import { homeDir } from "@tauri-apps/api/path";
import { localListDir, localStat } from "../api/local";
import {
  sftpCheckConflict,
  sftpDownload,
  sftpFetchForEdit,
  sftpList,
  sftpMkdir,
  sftpPushFromEdit,
  sftpReadText,
  sftpRemove,
  sftpAttrs,
  sftpRename,
  sftpSetAttrs,
  sftpStatus,
  sftpUpload,
} from "../api/sftp";
import type { ConflictChoice, ConflictInfo, RemoteAttrs, RemoteEntry } from "../types";
import { recordStartedTransfers } from "./transferQueue";
import { b64ToBytes, makeDecoder } from "../utils/bytes";
import { errText } from "../utils/error";
import { canMoveEntry, defaultSortDir, moveTargetPath, type SftpSortKey } from "../utils/sftp";
import { writeSftpSort } from "./persist";
import { store } from "./state";

export function resetSftp(status: "idle" | "error" = "idle", error = "") {
  stopEditWatch();
  store.sftp.status = status;
  store.sftp.error = error;
  store.sftp.remotePath = "";
  store.sftp.entries = [];
  store.sftp.selected = [];
  store.sftp.filter = "";
  store.sftp.dragEntry = null;
  store.sftp.preview = null;
  store.sftp.previewLoading = false;
  // 会话没了，转发列表与面板一起收掉（Rust 侧已在 disconnect 里停掉监听）
  store.forwards = [];
  store.forwardOpen = false;
}

/** 连接建立后调用：确认通道可用并把远端主目录读出来 */
export async function syncSftp() {
  // 本地终端没有远端文件系统：当作没有会话，把面板清空即可
  const local = store.localSessions.some((s) => s.id === store.activeTab);
  // 容器会话也没有 SFTP：容器里没有 sftp subsystem，
  // 退回去列宿主机目录只会让人以为「看到的是容器里的文件」，不如直说
  if (store.containerSessions.some((s) => s.id === store.activeTab)) {
    resetSftp("error", "容器会话没有 SFTP：文件在宿主机上，切回宿主机会话的标签再看");
    return;
  }
  const id = local ? "" : store.conn.sessionId;
  if (!id) {
    resetSftp();
    return;
  }
  store.sftp.status = "loading";
  store.sftp.error = "";
  try {
    const st = await sftpStatus(id);
    if (!st.ready) {
      resetSftp("error", st.error ?? "SFTP 通道不可用");
      return;
    }
    store.sftp.status = "ready";
    await listDir(st.cwd);
  } catch (e) {
    resetSftp("error", errText(e, "SFTP 初始化失败"));
  }
}

export async function listDir(path: string) {
  const id = store.conn.sessionId;
  if (!id) return;
  const changed = path !== store.sftp.remotePath;
  store.sftp.loading = true;
  try {
    const entries = await sftpList(id, path);
    store.sftp.entries = entries;
    store.sftp.remotePath = path;
    store.sftp.selected = [];
    // 进新目录清空筛选；同一目录刷新（上传完重列）保留筛选词
    if (changed) store.sftp.filter = "";
    store.sftp.status = "ready";
  } catch (e) {
    store.sftp.error = errText(e, "读取目录失败");
  } finally {
    store.sftp.loading = false;
  }
}

/** 点表头切换排序：同列再点反转方向，换列用该列默认方向，并记住偏好 */
export function toggleSftpSort(key: SftpSortKey) {
  if (store.sftp.sortKey === key) {
    store.sftp.sortDir = store.sftp.sortDir === "asc" ? "desc" : "asc";
  } else {
    store.sftp.sortKey = key;
    store.sftp.sortDir = defaultSortDir(key);
  }
  writeSftpSort({ key: store.sftp.sortKey, dir: store.sftp.sortDir });
}

/**
 * 拖拽移动：把条目移到目标远端目录（保持原名）。
 *
 * 先列一次目标目录查同名，避免服务端 rename 直接覆盖已有文件；改名成功后刷新当前目录。
 * 失败时抛出，由调用方落到面板错误条。
 */
export async function moveRemoteEntry(entry: RemoteEntry, targetDir: string) {
  const id = store.conn.sessionId;
  if (!id || !canMoveEntry(entry, targetDir)) return false;
  const target = moveTargetPath(entry, targetDir);
  if (target === entry.path) return false;
  const existing = await sftpList(id, targetDir);
  if (existing.some((e) => e.name === entry.name)) {
    throw new Error(`目标目录已存在同名项目：${entry.name}`);
  }
  await sftpRename(id, entry.path, target);
  await refreshDir();
  return true;
}

export function refreshDir() {
  if (store.sftp.remotePath) return listDir(store.sftp.remotePath);
}

/**
 * 在左列 SFTP 里定位一个远端绝对路径：切到它的父目录并选中它；目录就直接进去。
 *
 * 终端里点路径走这里。三种「没做到」如实返回给调用方，由它决定怎么提示：
 * - `nosftp`：本地标签或 SFTP 通道没起来，没有远端可定位；
 * - `missing`：列出来了但没这个条目（权限、软链、刚好被删）；
 * - `dir`：是个目录，已经进去（不是失败，只是没有"选中某一行"）。
 */
export async function revealRemotePath(path: string): Promise<"ok" | "dir" | "missing" | "nosftp"> {
  const id = store.conn.sessionId;
  if (!id) return "nosftp";
  if (store.sftp.status === "idle") await syncSftp();
  if (store.sftp.status !== "ready") return "nosftp";

  const clean = path.replace(/\/+$/, "") || "/";
  if (clean === "/") {
    await listDir("/");
    return "dir";
  }
  const cut = clean.lastIndexOf("/");
  const dir = cut <= 0 ? "/" : clean.slice(0, cut);
  const name = clean.slice(cut + 1);

  await listDir(dir);
  const hit = store.sftp.entries.find((e) => e.name === name);
  if (!hit) return "missing";
  if (hit.dir) {
    await listDir(hit.path);
    return "dir";
  }
  store.sftp.selected = [hit.path];
  return "ok";
}

// ---------------------------------------------------------------- 预览

/** 预览请求序号：关闭弹层或改看别的文件后，迟到的响应直接丢弃 */
let previewSeq = 0;
/**
 * 预览用的流式解码器：首块按后端探测出的编码建好，之后每块复用。
 * 跨块被截断的 GBK 双字节 / UTF-8 三字节由它自己缓冲，不必后端对齐边界。
 */
let previewDecoder: TextDecoder | null = null;

/** 打开文本预览：先取第一块，其余按需继续加载。二进制判定与编码探测由 Rust 侧决定。 */
export async function openPreview(e: RemoteEntry) {
  const id = store.conn.sessionId;
  if (!id || e.dir) return;
  const seq = ++previewSeq;
  store.sftp.previewLoading = true;
  store.sftp.error = "";
  try {
    const chunk = await sftpReadText(id, e.path, 0);
    if (seq !== previewSeq) return;
    const decoder = chunk.binary ? null : makeDecoder(chunk.encoding);
    previewDecoder = decoder;
    store.sftp.preview = {
      path: chunk.path,
      name: chunk.name,
      size: chunk.size,
      next: chunk.next,
      eof: chunk.eof,
      binary: chunk.binary,
      encoding: chunk.encoding,
      text: decoder ? decoder.decode(b64ToBytes(chunk.bytes), { stream: true }) : "",
      loaded: chunk.read,
      loadingMore: false,
    };
  } catch (err) {
    if (seq === previewSeq) store.sftp.error = errText(err, "读取文件失败");
  } finally {
    if (seq === previewSeq) store.sftp.previewLoading = false;
  }
}

/** 取下一块并追加。滚动到底部与「继续加载」按钮共用。 */
export async function loadMorePreview() {
  const pv = store.sftp.preview;
  const id = store.conn.sessionId;
  if (!pv || !id || pv.eof || pv.binary || pv.loadingMore) return;

  const seq = previewSeq;
  pv.loadingMore = true;
  try {
    // 把首块判定的编码带回去，保证整份文件用同一套解码
    const chunk = await sftpReadText(id, pv.path, pv.next, pv.encoding);
    if (seq !== previewSeq) return;
    const decoder = previewDecoder ?? makeDecoder(pv.encoding);
    previewDecoder = decoder;
    pv.text += decoder.decode(b64ToBytes(chunk.bytes), { stream: true });
    pv.next = chunk.next;
    pv.loaded += chunk.read;
    pv.eof = chunk.eof;
    // 读完再把解码器里缓冲的半个字符冲出来
    if (chunk.eof) pv.text += decoder.decode();
    if (chunk.size > 0) pv.size = chunk.size;
  } catch (err) {
    if (seq === previewSeq) store.sftp.error = errText(err, "继续读取失败");
  } finally {
    if (seq === previewSeq) pv.loadingMore = false;
  }
}

export function closePreview() {
  previewSeq += 1;
  previewDecoder = null;
  store.sftp.preview = null;
  store.sftp.previewLoading = false;
}

function joinRemote(dir: string, name: string) {
  const d = dir.replace(/\/+$/, "");
  return d ? `${d}/${name}` : `/${name}`;
}

export async function makeDir(name: string) {
  const id = store.conn.sessionId;
  if (!id || !name.trim()) return;
  await sftpMkdir(id, joinRemote(store.sftp.remotePath, name.trim()));
  await refreshDir();
}

export async function renameEntry(from: string, to: string) {
  const id = store.conn.sessionId;
  if (!id || !to.trim()) return;
  const parent = from.slice(0, from.lastIndexOf("/"));
  await sftpRename(id, from, joinRemote(parent, to.trim()));
  await refreshDir();
}

export async function removeEntry(e: RemoteEntry) {
  const id = store.conn.sessionId;
  if (!id) return;
  await sftpRemove(id, e.path, e.dir);
  await refreshDir();
}

// ---------------------------------------------------------------- 上传

export async function pickAndUpload() {
  const picked = await open({ multiple: true, title: "选择要上传的文件" });
  if (!picked) return;
  const paths = Array.isArray(picked) ? picked : [picked];
  await uploadPaths(paths);
}

/** 整目录上传。系统对话框不支持文件和目录混选，所以单独一个入口。 */
export async function pickAndUploadDir() {
  const picked = await open({ directory: true, title: "选择要上传的文件夹" });
  if (!picked) return;
  await uploadPaths([String(picked)]);
}

/**
 * 双栏模式：左侧是本机目录。
 *
 * 故意不做「跟随系统主题/记忆上次路径」这类花活——第一次打开落在用户主目录，
 * 之后只跟这棵目录树走。路径拼接同时兼容 `\` 与 `/`，Windows 上不会拼出
 * `C:\Users\a/b` 这种混合路径。
 */
export async function openLocalDir(path: string) {
  if (!path) return;
  store.sftp.localLoading = true;
  store.sftp.localError = "";
  try {
    store.sftp.localEntries = await localListDir(path);
    store.sftp.localPath = path;
  } catch (e) {
    store.sftp.localError = errText(e, "读取本地目录失败");
  } finally {
    store.sftp.localLoading = false;
  }
}

/** 本地目录的上一级：到根就原地不动，不抛错 */
export function localParentDir(): string {
  const p = store.sftp.localPath;
  if (!p) return p;
  const sep = p.includes("\\") ? "\\" : "/";
  const parts = p.split(/[\\/]/).filter(Boolean);
  // Windows 的 "C:\" 只有一段，不能再往上
  if (parts.length <= 1) return p;
  parts.pop();
  const head = parts.join(sep);
  return p.startsWith("\\") || p.startsWith("/") ? `${sep}${head}` : `${head}${sep}`;
}

/** 打开/关闭双栏，首次打开时把本机目录落到用户主目录 */
export async function toggleDual() {
  store.sftp.dual = !store.sftp.dual;
  if (store.sftp.dual && !store.sftp.localPath) {
    const home = await homeDir().catch(() => "");
    if (home) await openLocalDir(home);
  }
}

/** 双栏里把选中的本机文件/文件夹传到当前远端目录 —— 复用拖拽那条链路 */
export async function uploadLocalPaths(paths: string[]) {
  if (!paths.length) return;
  if (paths.length === 1 && !paths[0]) return;
  await uploadPaths(paths);
}

/** 上传一批本地绝对路径（选择器与拖拽共用）：先探同名，再决定是否弹冲突确认 */
export async function uploadPaths(paths: string[]) {
  const id = store.conn.sessionId;
  if (!id || !paths.length) return;

  // 先探同名，避免 create() 直接截断覆盖；探测失败按「无冲突」处理，照常上传
  const conflicts: ConflictInfo[] = await sftpCheckConflict(id, paths, store.sftp.remotePath).catch(
    () => []
  );

  if (conflicts.length) {
    store.sftp.pendingUpload = { paths, conflicts };
    return;
  }
  await startUpload(id, paths, store.sftp.remotePath);
}

/**
 * 冲突弹窗的选择：按文件处理。
 * 覆盖 / 无冲突走普通上传；「保留两者」单独一批交给后端自动改名，避免互相顶掉。
 */
export async function resolveUploadChoices(choices: Record<string, ConflictChoice>) {
  const pending = store.sftp.pendingUpload;
  const id = store.conn.sessionId;
  store.sftp.pendingUpload = null;
  if (!pending || !id) return;

  const conflictByPath = new Map(pending.conflicts.map((c) => [c.localPath, c]));
  const overwrite: string[] = [];
  const keep: string[] = [];
  const newerDirs: string[] = [];
  for (const p of pending.paths) {
    const c = conflictByPath.get(p);
    if (!c) {
      overwrite.push(p);
      continue;
    }
    const choice = choices[p] ?? "skip";
    if (choice === "overwrite") overwrite.push(p);
    else if (choice === "keep") keep.push(p);
    else if (choice === "newer") newerDirs.push(p);
  }

  const jobs: Promise<void>[] = [];
  if (overwrite.length) jobs.push(startUpload(id, overwrite, store.sftp.remotePath));
  if (keep.length)
    jobs.push(startUpload(id, keep, store.sftp.remotePath, { renameConflicts: true }));
  if (newerDirs.length)
    jobs.push(startUpload(id, newerDirs, store.sftp.remotePath, { syncNewer: true }));
  await Promise.all(jobs);
}

/** 稳定会话标识：当前活动标签 id 即会话配置 id，用于队列持久化后找回连接 */
function currentSessionKey(): string {
  return store.activeTab || "";
}

function startUpload(
  id: string,
  paths: string[],
  remoteDir: string,
  opts: { renameConflicts?: boolean; syncNewer?: boolean } = {}
) {
  return sftpUpload(
    id,
    paths,
    remoteDir,
    false,
    store.ui.verifyTransfers,
    opts.renameConflicts === true,
    opts.syncNewer === true
  ).then((tids) => {
    recordStartedTransfers(currentSessionKey(), "up", paths, remoteDir, tids);
  });
}

function startDownload(id: string, paths: string[], localDir: string) {
  return sftpDownload(id, paths, localDir, false, store.ui.verifyTransfers).then((tids) => {
    recordStartedTransfers(currentSessionKey(), "down", paths, localDir, tids);
  });
}

// ---------------------------------------------------------------- 下载

export async function pickAndDownload(entries: RemoteEntry[]) {
  await pickAndDownloadPaths(entries.map((e) => e.path));
}

/** 只要路径就能下：预览弹层手里只有 path，没有完整的 RemoteEntry */
export async function pickAndDownloadPaths(paths: string[]) {
  const id = store.conn.sessionId;
  if (!id || !paths.length) return;
  const dir = await open({ directory: true, title: "选择下载到的本地目录" });
  if (!dir) return;
  await startDownload(id, paths, String(dir));
}

/** 双栏里把远端选中项直接下到本机当前目录，不再弹目录选择 */
export async function downloadToLocalDir(paths: string[], dir: string) {
  const id = store.conn.sessionId;
  if (!id || !paths.length || !dir) return;
  await startDownload(id, paths, dir);
}

// ---------------------------------------------------------------- 外部编辑器

let editTimer: number | null = null;

/** 停掉轮询并清空编辑态（断开连接、用户点「结束」都走这里） */
export function stopEditWatch() {
  if (editTimer !== null) {
    window.clearInterval(editTimer);
    editTimer = null;
  }
  store.sftp.editing = null;
}

function startEditWatch() {
  if (editTimer !== null) window.clearInterval(editTimer);
  editTimer = window.setInterval(() => {
    void checkEdited();
  }, 1500);
}

/**
 * 轮询本地文件的 mtime：变了说明用户在编辑器里存过盘，立刻回传。
 *
 * 不用文件监听是因为各平台 watcher 行为不一致（有的在保存时才触发、有的写临时文件再改名），
 * 1.5 秒一次 stat 的成本可以忽略，行为却是确定的。
 */
async function checkEdited() {
  const cur = store.sftp.editing;
  if (!cur) {
    stopEditWatch();
    return;
  }
  if (cur.state === "saving" || cur.sessionId !== store.conn.sessionId) return;
  try {
    const [info] = await localStat([cur.localPath]);
    const mtime = info?.mtime ?? 0;
    if (!mtime || mtime === cur.mtime) return;
    cur.state = "saving";
    await sftpPushFromEdit(cur.sessionId, cur.remotePath, cur.localPath);
    cur.mtime = mtime;
    cur.state = "saved";
    cur.savedAt = Date.now();
    // 文件正好在当前目录里，顺手刷新一下大小与时间
    const dir = store.sftp.remotePath.replace(/\/+$/, "");
    if (dir && cur.remotePath.startsWith(`${dir}/`)) refreshDir();
  } catch (err) {
    cur.state = "error";
    store.sftp.error = errText(err, "回传失败");
  }
}

/** 用系统默认程序打开远端文件；之后的保存会自动回传 */
export async function openInEditor(e: RemoteEntry) {
  const id = store.conn.sessionId;
  if (!id || e.dir) return;
  try {
    const localPath = await sftpFetchForEdit(id, e.path);
    await openPath(localPath);
    const [info] = await localStat([localPath]);
    store.sftp.editing = {
      sessionId: id,
      remotePath: e.path,
      localPath,
      mtime: info?.mtime ?? 0,
      state: "idle",
      savedAt: 0,
    };
    startEditWatch();
  } catch (err) {
    store.sftp.error = errText(err, "用编辑器打开失败");
  }
}

// ---------------------------------------------------------------- 权限 / 属主

/** 打开权限对话框前先读一次真实属性：列表里的 perm 串没有 uid/gid */
export async function fetchRemoteAttrs(path: string): Promise<RemoteAttrs> {
  const id = store.conn.sessionId;
  if (!id) throw new Error("尚未连接");
  return sftpAttrs(id, path);
}

export async function applyRemoteAttrs(
  path: string,
  mode: number | null,
  uid: number | null,
  gid: number | null
): Promise<RemoteAttrs> {
  const id = store.conn.sessionId;
  if (!id) throw new Error("尚未连接");
  const next = await sftpSetAttrs(id, path, mode, uid, gid);
  await refreshDir();
  return next;
}
