/**
 * 虚拟滚动的可视区间计算。
 *
 * 抽成纯函数有两个原因：这类下标运算最容易在边界上出错（空列表、滚到底、
 * 不足一屏、超大 overscan），而脱离 DOM 才能把这些情况逐条测掉。
 */

export interface Range {
  /** 第一个要渲染的行下标（含） */
  start: number;
  /** 最后一个要渲染的行下标（不含） */
  end: number;
}

/**
 * @param scrollTop   容器已滚动的像素
 * @param viewportH   容器可视高度
 * @param rowH        单行高度
 * @param total       总行数
 * @param overscan    上下各多渲染几行，抵消快速滚动时的白屏
 */
export function visibleRange(
  scrollTop: number,
  viewportH: number,
  rowH: number,
  total: number,
  overscan = 6
): Range {
  if (total <= 0 || rowH <= 0) return { start: 0, end: 0 };

  const top = Math.max(0, scrollTop);
  const first = Math.floor(top / rowH) - overscan;
  // 底部按"视口最后一行"算，再补 overscan；ceil 保证半行也渲染出来
  const last = Math.ceil((top + Math.max(0, viewportH)) / rowH) + overscan;

  const start = Math.min(Math.max(0, first), total);
  const end = Math.min(Math.max(start, last), total);
  return { start, end };
}

/**
 * 变高行的可视区间：分组标题 34px 与主机行 44px 混排时，行号乘行高就不成立了。
 *
 * `tops` 是前缀和，`tops[i]` 是第 i 行的顶边、`tops[n]` 是内容总高（长度 n + 1）。
 * 两次二分定位首尾行，再各留 overscan，避免快速滚动时上下露白。
 */
export function visibleRangeByOffsets(
  tops: number[],
  scrollTop: number,
  viewportH: number,
  overscan = 4
): Range {
  const total = Math.max(0, tops.length - 1);
  if (total <= 0) return { start: 0, end: 0 };

  const top = Math.max(0, scrollTop);
  const bottom = top + Math.max(0, viewportH);

  // 第一行：它自己的底边在 top 之下
  let lo = 0;
  let hi = total - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (tops[mid + 1] > top) hi = mid;
    else lo = mid + 1;
  }
  const first = lo;

  // 最后一行：它的顶边还没越过视口底
  let a = first;
  let b = total - 1;
  while (a < b) {
    const mid = (a + b + 1) >> 1;
    if (tops[mid] < bottom) a = mid;
    else b = mid - 1;
  }
  const last = a;

  return {
    start: Math.max(0, first - overscan),
    end: Math.min(total, last + 1 + overscan),
  };
}
