/**
 * SFTP 列表的纯逻辑：筛选、排序、面包屑与拖拽移动校验。
 *
 * 抽成纯函数便于单测；组件只负责绑定状态与处理拖拽事件。
 */

import type { ConflictChoice, ConflictInfo } from "../types";

export type SftpSortKey = "name" | "size" | "mtime";
export type SftpSortDir = "asc" | "desc";

export interface SortableEntry {
  name: string;
  dir: boolean;
  size: number;
  mtime: number;
}

export interface PathCrumb {
  label: string;
  path: string;
}

/** 切换排序列时的默认方向：名称从 A 到 Z，大小与时间更常看最大的/最新的 */
export function defaultSortDir(key: SftpSortKey): SftpSortDir {
  return key === "name" ? "asc" : "desc";
}

function compareName(a: string, b: string): number {
  const c = a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
  return c !== 0 ? c : a < b ? -1 : a > b ? 1 : 0;
}

/**
 * 按名称关键字筛选（不区分大小写），并按列排序。
 *
 * 目录永远排在文件前面；排序方向只在各自组内生效（大小、时间都对目录无意义时
 * 仍按名称排，避免顺序随机）。同值时用名称升序兜底，保证每次顺序一致。
 */
export function filterAndSortEntries<T extends SortableEntry>(
  entries: readonly T[],
  opts: { query?: string; sortKey?: SftpSortKey; sortDir?: SftpSortDir } = {}
): T[] {
  const q = (opts.query ?? "").trim().toLowerCase();
  const key = opts.sortKey ?? "name";
  const sign = opts.sortDir === "desc" ? -1 : 1;
  const out = q ? entries.filter((e) => e.name.toLowerCase().includes(q)) : [...entries];
  out.sort((a, b) => {
    if (a.dir !== b.dir) return a.dir ? -1 : 1;
    const c =
      key === "name"
        ? compareName(a.name, b.name)
        : key === "size"
          ? a.size - b.size
          : a.mtime - b.mtime;
    if (c !== 0) return c * sign;
    return compareName(a.name, b.name);
  });
  return out;
}

/** 当前筛选命中的项目数（没有筛选词时就是全部） */
export function countMatched(entries: readonly SortableEntry[], query: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return entries.length;
  return entries.filter((e) => e.name.toLowerCase().includes(q)).length;
}

/** 本地路径的面包屑：Windows 盘符、UNC 与 POSIX 路径都拆成可点击的层级 */
export function buildLocalCrumbs(path: string): PathCrumb[] {
  if (!path) return [];
  const norm = path.replace(/\\/g, "/");
  // UNC：\\server\share\dir，根层级是 \\server\share
  if (norm.startsWith("//")) {
    const parts = norm.slice(2).split("/").filter(Boolean);
    if (parts.length < 2) return [];
    const out: PathCrumb[] = [
      { label: `\\\\${parts[0]}\\${parts[1]}`, path: `\\\\${parts[0]}\\${parts[1]}` },
    ];
    let cur = out[0].path;
    for (let i = 2; i < parts.length; i++) {
      cur = `${cur}\\${parts[i]}`;
      out.push({ label: parts[i], path: cur });
    }
    return out;
  }
  const parts = norm.split("/").filter(Boolean);
  if (/^[A-Za-z]:$/.test(parts[0] ?? "")) {
    const root = parts[0];
    const out: PathCrumb[] = [{ label: root, path: `${root}\\` }];
    let cur = out[0].path;
    for (let i = 1; i < parts.length; i++) {
      cur = cur.endsWith("\\") ? `${cur}${parts[i]}` : `${cur}\\${parts[i]}`;
      out.push({ label: parts[i], path: cur });
    }
    return out;
  }
  const out: PathCrumb[] = [{ label: "/", path: "/" }];
  let cur = "";
  for (const p of parts) {
    cur += `/${p}`;
    out.push({ label: p, path: cur });
  }
  return out;
}

function trimRemote(p: string): string {
  return p.replace(/\/+$/, "") || "/";
}

/**
 * 拖拽移动前的校验：已在目标目录、拖进自己或自己的子孙目录、目标不是绝对路径时拒绝。
 * 把文件移到其所在目录不算移动，直接忽略。
 */
export function canMoveEntry(entry: { path: string; dir: boolean }, targetDir: string): boolean {
  if (!targetDir.trim()) return false;
  const dir = trimRemote(targetDir);
  if (!dir.startsWith("/")) return false;
  const parent = trimRemote(entry.path.slice(0, entry.path.lastIndexOf("/")) || "/");
  if (dir === parent) return false;
  if (entry.dir) {
    const self = trimRemote(entry.path);
    if (dir === self || dir.startsWith(self === "/" ? "/" : `${self}/`)) return false;
  }
  return true;
}

/** 移动后的目标完整路径：远端目录 + 原名 */
export function moveTargetPath(entry: { name: string }, targetDir: string): string {
  const dir = trimRemote(targetDir);
  return dir === "/" ? `/${entry.name}` : `${dir}/${entry.name}`;
}

/**
 * 「只传较新文件」的逐文件选择：
 * - 同名目录选「仅同步较新」（增量合并，目录内不旧于本地的文件跳过）；
 * - 目录与文件类型不一致时保留两者，避免覆盖后结构对不上；
 * - 文件本地 mtime 比远端新（或远端拿不到 mtime）就覆盖，否则跳过。
 */
export function newerConflictChoices(
  conflicts: readonly ConflictInfo[]
): Record<string, ConflictChoice> {
  const out: Record<string, ConflictChoice> = {};
  for (const c of conflicts) {
    if (c.localDir && c.remoteDir) out[c.localPath] = "newer";
    else if (c.localDir || c.remoteDir) out[c.localPath] = "keep";
    else if (c.remoteMtime <= 0 || c.localMtime > c.remoteMtime) out[c.localPath] = "overwrite";
    else out[c.localPath] = "skip";
  }
  return out;
}

/** 冲突里默认选择跳过，用户再逐项改成覆盖或保留两者 */
export function defaultConflictChoices(
  conflicts: readonly ConflictInfo[]
): Record<string, ConflictChoice> {
  return Object.fromEntries(conflicts.map((c) => [c.localPath, "skip" as const]));
}
