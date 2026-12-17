/**
 * 命令面板的排序与分组：拆成纯函数，方便单测。
 *
 * 面板本身只负责画和收键盘，怎么「排」是这里的事：评分、主机限流、
 * 相邻同组合并。规则改起来也集中在一处。
 */

/** 面板里的一行：只要能读到这三个字段就能参与排序 */
export interface PaletteRow {
  title: string;
  sub: string;
  group: string;
}

/** 搜索时最多回多少条主机：主机是长尾，其余（动作 / 标签）不限 */
export const PALETTE_HOST_MAX = 30;

/** 主机在结果里的分组名：限流只针对这一组 */
export const PALETTE_HOST_GROUP = "主机";

/**
 * 命中评分，越小越靠前：
 * 0 = 标题前缀命中，1 = 标题包含，2 = 副标题包含，-1 = 不命中。
 * 前缀优先是因为「输 web 想先看到 web-01」比「名字中间带 web」更符合直觉。
 */
export function paletteScore(title: string, sub: string, key: string): number {
  const t = title.toLowerCase();
  if (t.startsWith(key)) return 0;
  if (t.includes(key)) return 1;
  if (sub.toLowerCase().includes(key)) return 2;
  return -1;
}

/**
 * 按 key 过滤 + 排序，并对主机组做限流。
 * 同分保持入参原顺序（调用方已按星标 / 分组排过），空 key 原样返回。
 */
export function rankPalette<T extends PaletteRow>(
  rows: readonly T[],
  key: string,
  hostMax: number = PALETTE_HOST_MAX
): T[] {
  const k = key.trim().toLowerCase();
  if (!k) return [...rows];

  const scored: { row: T; score: number }[] = [];
  for (const row of rows) {
    const score = paletteScore(row.title, row.sub, k);
    if (score >= 0) scored.push({ row, score });
  }
  scored.sort((a, b) => a.score - b.score);

  const out: T[] = [];
  let hosts = 0;
  for (const { row } of scored) {
    if (row.group === PALETTE_HOST_GROUP) {
      hosts += 1;
      if (hosts > hostMax) continue;
    }
    out.push(row);
  }
  return out;
}

/** 相邻同组压成一段：面板只在每段开头画一次组名 */
export function groupPalette<T extends PaletteRow>(
  rows: readonly T[]
): { group: string; start: number; count: number }[] {
  const out: { group: string; start: number; count: number }[] = [];
  rows.forEach((row, index) => {
    const last = out[out.length - 1];
    if (last && last.group === row.group) last.count += 1;
    else out.push({ group: row.group, start: index, count: 1 });
  });
  return out;
}
