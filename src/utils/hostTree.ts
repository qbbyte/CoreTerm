/**
 * 左列会话树的「行」构建。
 *
 * 为什么不复用 HostsBoard 那套「目录树筛选 + 右侧宽表」：左列只有 212–300px，
 * 宽表里的地址、用户、标签、备注一列都放不下；窄的地方只放结构，名字一行说清。
 * 所以这里是另一套视图：一棵可折叠的树，分组行 + 主机行交替拍平成一维数组，
 * 交给 v-for 渲染（不用递归组件，折叠时也不用重建组件树）。
 *
 * 纯函数、无 Vue 依赖，单测在 hostTree.test.ts。
 */

import type { SessionMeta } from "../types";
import { normalizeGroup, type GroupNode } from "./groups";

export interface HostRow {
  /** group：分组节点；host：会话 */
  type: "group" | "host";
  /** 分组路径（未分组是空串）或会话 id */
  key: string;
  /** 缩进层级，分组从 0 起，它下面的主机是 depth + 1 */
  depth: number;
  label: string;
  /** 分组下（含子目录）的主机数 */
  count?: number;
  /** 这个分组自己还有子目录 */
  kids?: boolean;
  /** 已折叠 */
  closed?: boolean;
  /** 「未分组」是虚拟节点，不是真的目录，样式上弱化 */
  ungrouped?: boolean;
  session?: SessionMeta;
}

/** 搜名字、地址、`user@host`、所属分组；空查询一律视为命中 */
export function matchSession(s: SessionMeta, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) return true;
  return (
    s.name.toLowerCase().includes(needle) ||
    s.host.toLowerCase().includes(needle) ||
    s.user.toLowerCase().includes(needle) ||
    `${s.user}@${s.host}`.toLowerCase().includes(needle) ||
    s.group.toLowerCase().includes(needle)
  );
}

/**
 * 把分组树拍平成行。
 *
 * 顺序与资源管理器一致：分组行 → 子目录 → 本层主机。这样「未分组」永远在
 * 最下面（groupTree 保证它排最后），点开一个大分组时自己那几台机器不会被
 * 一堆子目录顶到看不见的地方…… 反过来想更直观：先看结构，再看东西。
 *
 * 搜索时不做结构：查询命中就直接按会话列表拍平，分组行不出现 —— 窄列里
 * 「搜索结果散落在折叠的目录里」比没有搜索结果更让人恼火。
 */
export function hostRows(
  sessions: SessionMeta[],
  tree: GroupNode[],
  collapsed: Set<string>,
  query: string
): HostRow[] {
  const q = query.trim();
  if (q) {
    return sessions
      .filter((s) => matchSession(s, q))
      .map((s) => ({
        type: "host" as const,
        key: s.id,
        depth: 0,
        label: s.name,
        session: s,
      }));
  }

  const out: HostRow[] = [];

  const walk = (nodes: GroupNode[]) => {
    for (const n of nodes) {
      const closed = collapsed.has(n.path);
      out.push({
        type: "group",
        key: n.path,
        depth: n.depth,
        label: n.name,
        count: n.total,
        kids: n.children.length > 0,
        closed,
        ungrouped: n.path === "",
      });
      if (closed) continue;
      // 子目录先来
      walk(n.children);
      // 再是本层直接挂着的会话
      for (const s of sessions) {
        if (normalizeGroup(s.group) !== n.path) continue;
        out.push({
          type: "host",
          key: s.id,
          depth: n.depth + 1,
          label: s.name,
          session: s,
        });
      }
    }
  };

  walk(tree);
  return out;
}

/**
 * 「最近连接」伪分组：最近用过的几台放在树顶，省掉「先找组再找机器」。
 * `recent` 是倒序的会话 id，删掉的会话在这里自然被过滤掉。
 */
export function recentRows(sessions: SessionMeta[], recent: string[], limit = 5): SessionMeta[] {
  if (!recent.length) return [];
  const byId = new Map(sessions.map((s) => [s.id, s]));
  const out: SessionMeta[] = [];
  for (const id of recent) {
    const s = byId.get(id);
    if (!s) continue;
    out.push(s);
    if (out.length >= limit) break;
  }
  return out;
}
