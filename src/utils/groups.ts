/**
 * 会话分组的路径工具。
 *
 * 分组不是一张独立的表，就是会话上的一个字符串：`生产/华东/Web`。
 * 这样存盘格式不变（老数据的 `生产` 天然就是一层），空分组也不会残留 ——
 * 树是从会话里现算出来的，删掉最后一台机器，那个文件夹自己就没了。
 */

import type { SessionMeta } from "../types";

export const GROUP_SEP = "/";
/** 没填分组的主机挂在这个虚拟节点下（path 为空串） */
export const UNGROUPED = "未分组";

/** 把 ` a / b ` 这类输入收敛成 `a/b`：去首尾空格、丢掉空段 */
export function normalizeGroup(raw: string): string {
  return raw
    .split(GROUP_SEP)
    .map((s) => s.trim())
    .filter(Boolean)
    .join(GROUP_SEP);
}

/** 路径拆段；空分组返回空数组 */
export function splitGroup(group: string): string[] {
  return normalizeGroup(group).split(GROUP_SEP).filter(Boolean);
}

/** 分组路径的显示名（最后一段） */
export function leafName(group: string): string {
  const parts = splitGroup(group);
  return parts.length ? parts[parts.length - 1] : "";
}

/** 某台主机是否属于 `path` 这棵子树（含自身） */
export function underGroup(group: string, path: string): boolean {
  const g = normalizeGroup(group);
  if (!path) return g === "";
  return g === path || g.startsWith(`${path}${GROUP_SEP}`);
}

export interface GroupNode {
  /** 完整路径，根级节点就是它自己的名字；未分组节点为空串 */
  path: string;
  /** 显示名（路径最后一段，或「未分组」） */
  name: string;
  depth: number;
  /** 直接挂在这一层的会话数 */
  own: number;
  /** 含所有子目录的会话数 */
  total: number;
  children: GroupNode[];
}

interface Draft {
  node: GroupNode;
  kids: Map<string, Draft>;
}

function emptyNode(path: string, name: string, depth: number): Draft {
  return {
    node: { path, name, depth, own: 0, total: 0, children: [] },
    kids: new Map(),
  };
}

/**
 * 从会话列表算出分组树。
 *
 * `extras` 是没有任何主机的空目录路径：树不能只由会话推导，否则「先建目录再放机器」
 * 永远做不到。`order` 是同级目录的手动顺序（父路径 → 子名字），没列到的仍按拼音排。
 *
 * 排序：手工顺序优先，其次同级按名字做 `localeCompare("zh")`，中文按拼音排；
 * `未分组` 永远在最后 —— 它不是一个真的分组，放在中间会打乱「按字母找组」的肌肉记忆。
 */
export function groupTree(
  sessions: SessionMeta[],
  extras: string[] = [],
  order: Record<string, string[]> = {}
): GroupNode[] {
  const roots = new Map<string, Draft>();

  const ensure = (parts: string[]): Draft => {
    let level = roots;
    let parent: Draft | null = null;
    let path = "";
    for (let i = 0; i < parts.length; i += 1) {
      path = path ? `${path}${GROUP_SEP}${parts[i]}` : parts[i];
      let d = level.get(parts[i]);
      if (!d) {
        d = emptyNode(path, parts[i], i);
        level.set(parts[i], d);
        if (parent) parent.node.children.push(d.node);
      }
      parent = d;
      level = d.kids;
    }
    return parent!;
  };

  let ungrouped: Draft | null = null;

  // 空目录先建出来：后面有主机挂上去时复用同一个节点，计数照常累加
  for (const p of extras) {
    const parts = splitGroup(p);
    if (parts.length) ensure(parts);
  }

  for (const s of sessions) {
    const parts = splitGroup(s.group);
    if (parts.length) {
      ensure(parts).node.own += 1;
    } else {
      if (!ungrouped) {
        // 空 path 就是「未分组」这个虚拟节点，排序时固定排最后
        ungrouped = emptyNode("", UNGROUPED, 0);
        roots.set(UNGROUPED, ungrouped);
      }
      ungrouped.node.own += 1;
    }
  }

  // total = 自身 + 所有子孙，自底向上累加一遍
  const sum = (n: GroupNode): number => {
    n.total = n.own + n.children.reduce((acc, c) => acc + sum(c), 0);
    return n.total;
  };

  const list = [...roots.values()].map((d) => d.node);
  for (const n of list) sum(n);

  const sort = (nodes: GroupNode[], parent: string) => {
    const want = order[parent] ?? [];
    // 手工排过的按顺序靠前，没排过的（新加的目录）落在后面继续按拼音
    const rank = (name: string) => {
      const i = want.indexOf(name);
      return i < 0 ? Number.MAX_SAFE_INTEGER : i;
    };
    nodes.sort((a, b) => {
      const au = a.path === "";
      const bu = b.path === "";
      if (au !== bu) return au ? 1 : -1;
      const ra = rank(a.name);
      const rb = rank(b.name);
      if (ra !== rb) return ra - rb;
      return a.name.localeCompare(b.name, "zh");
    });
    for (const n of nodes) sort(n.children, n.path);
  };
  sort(list, "");

  return list;
}

/** 树里所有分组的完整路径（新建会话时给建议用），不含「未分组」；空目录也算 */
export function allGroupPaths(sessions: SessionMeta[], extras: string[] = []): string[] {
  const set = new Set<string>();
  for (const s of sessions) {
    const parts = splitGroup(s.group);
    for (let i = 1; i <= parts.length; i += 1) set.add(parts.slice(0, i).join(GROUP_SEP));
  }
  for (const p of extras) {
    const parts = splitGroup(p);
    for (let i = 1; i <= parts.length; i += 1) set.add(parts.slice(0, i).join(GROUP_SEP));
  }
  return [...set].sort((a, b) => a.localeCompare(b, "zh"));
}

// ------------------------------------------------------------ 移动与改名

/** 父路径 + 名字拼成一条完整路径；父为空就是根级 */
export function joinGroup(parent: string, name: string): string {
  const p = normalizeGroup(parent);
  const n = normalizeGroup(name);
  if (!p) return n;
  if (!n) return p;
  return `${p}${GROUP_SEP}${n}`;
}

/** 路径的父目录；根级返回空串 */
export function parentOf(group: string): string {
  const parts = splitGroup(group);
  return parts.slice(0, -1).join(GROUP_SEP);
}

/**
 * 把 `from` 子树整体换到 `to` 下：前缀替换，其余段保留。
 *
 * `to` 为空串表示挪到根级。返回这条路径在新树里的位置（供 UI 校验与选中）。
 */
export function rebase(group: string, from: string, to: string): string {
  const g = normalizeGroup(group);
  const f = normalizeGroup(from);
  const t = normalizeGroup(to);
  if (!f) return t ? joinGroup(t, g) : g;
  // 挪到根级时，节点自己保留叶子名（`生产/华东` → `华东`），不能整个塌成空串
  if (g === f) return t || splitGroup(f).slice(-1)[0];
  if (!g.startsWith(`${f}${GROUP_SEP}`)) return g;
  const rest = g.slice(f.length + 1);
  return t ? joinGroup(t, rest) : rest;
}

/** `path` 是否是 `root` 的真子孙（拖拽时禁止把目录拖进自己肚子里） */
export function isInside(path: string, root: string): boolean {
  const r = normalizeGroup(root);
  const p = normalizeGroup(path);
  if (!r || !p) return false;
  return p.startsWith(`${r}${GROUP_SEP}`);
}

export interface GroupPatch {
  id: string;
  group: string;
}

function patchOf(sessions: SessionMeta[], next: (s: SessionMeta) => string | null): GroupPatch[] {
  const out: GroupPatch[] = [];
  for (const s of sessions) {
    const g = next(s);
    if (g === null) continue;
    if (normalizeGroup(s.group ?? "") === g) continue;
    out.push({ id: s.id, group: g });
  }
  return out;
}

/** 把一棵子树挪到 `parent` 底下（`parent` 空串 = 根级） */
export function movePlan(sessions: SessionMeta[], from: string, parent: string): GroupPatch[] {
  const f = normalizeGroup(from);
  if (!f) return [];
  const leaf = splitGroup(f).slice(-1)[0];
  const to = joinGroup(parent, leaf);
  // 原地不动，或者要挪进自己的子孙里（那会丢节点）
  if (to === f || isInside(to, f)) return [];
  return patchOf(sessions, (s) =>
    underGroup(s.group ?? "", f) ? rebase(s.group ?? "", f, to) : null
  );
}

/** 改名：同父级下换一个名字，子树跟着走；撞上同名目录就等于合并 */
export function renamePlan(sessions: SessionMeta[], path: string, name: string): GroupPatch[] {
  const p = normalizeGroup(path);
  const n = normalizeGroup(name);
  if (!p || !n) return [];
  const to = joinGroup(parentOf(p), n);
  if (to === p) return [];
  return patchOf(sessions, (s) =>
    underGroup(s.group ?? "", p) ? rebase(s.group ?? "", p, to) : null
  );
}

/** 解散一个目录：组内主机全部退回「未分组」，主机本身不删 */
export function dissolvePlan(sessions: SessionMeta[], path: string): GroupPatch[] {
  const p = normalizeGroup(path);
  return patchOf(sessions, (s) => (underGroup(s.group ?? "", p) ? "" : null));
}

/** 把一批主机放进某个目录（`path` 空串 = 未分组） */
export function assignPlan(ids: string[], path: string): GroupPatch[] {
  return ids.map((id) => ({ id, group: normalizeGroup(path) }));
}
