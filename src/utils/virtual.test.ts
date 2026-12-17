import { describe, expect, it } from "vitest";

import { visibleRange, visibleRangeByOffsets } from "./virtual";

const ROW = 26;

describe("visibleRange", () => {
  it("空列表不渲染任何行", () => {
    expect(visibleRange(0, 500, ROW, 0)).toEqual({ start: 0, end: 0 });
  });

  it("行高为 0 时不除零，直接当作空", () => {
    expect(visibleRange(0, 500, 0, 100)).toEqual({ start: 0, end: 0 });
  });

  it("未滚动时从 0 开始，覆盖一屏 + overscan", () => {
    // 500px 可视 ≈ 19.2 行 → 20，上 overscan 被 clamp 到 0，下 6
    expect(visibleRange(0, 500, ROW, 1000, 6)).toEqual({ start: 0, end: 26 });
  });

  it("滚到中间时上下各留 overscan", () => {
    const top = ROW * 100;
    const r = visibleRange(top, 500, ROW, 1000, 6);
    expect(r.start).toBe(94);
    expect(r.end).toBe(126);
  });

  it("滚到底不会越界", () => {
    // 1000 行共 26000px，最后一步可视区高 500
    const r = visibleRange(26000 - 500, 500, ROW, 1000, 6);
    expect(r.end).toBe(1000);
    expect(r.start).toBeLessThanOrEqual(r.end);
  });

  it("列表不足一屏时全量渲染", () => {
    expect(visibleRange(0, 500, ROW, 3)).toEqual({ start: 0, end: 3 });
  });

  it("overscan 超过总行数也只取到末尾", () => {
    expect(visibleRange(0, 100, ROW, 5, 100)).toEqual({ start: 0, end: 5 });
  });
});

describe("visibleRangeByOffsets", () => {
  /** 34 / 44 交替：模拟「分组标题 + 主机行」混排 */
  function mixed(n: number): number[] {
    const tops = [0];
    for (let i = 0; i < n; i += 1) tops.push(tops[i] + (i % 3 === 0 ? 34 : 44));
    return tops;
  }

  it("空列表返回空区间", () => {
    expect(visibleRangeByOffsets([0], 0, 500)).toEqual({ start: 0, end: 0 });
  });

  it("未滚动时从 0 起，只按实际高度算到视口底 + overscan", () => {
    const tops = mixed(100);
    const r = visibleRangeByOffsets(tops, 0, 300, 0);
    // 前 7 行：34 + 44 + 44 + 34 + 44 + 44 + 34 = 278，第 8 行跨进视口
    expect(r.start).toBe(0);
    expect(r.end).toBe(8);
  });

  it("滚到中间时区间跟着前缀和走，不会因行高不同而漂移", () => {
    const tops = mixed(100);
    const r = visibleRangeByOffsets(tops, tops[50], 300, 0);
    expect(r.start).toBe(50);
    expect(r.end).toBeGreaterThan(50);
    // 渲染到的最后一行顶边必须还在视口内（允许正好等于视口底的全高边界）
    expect(tops[r.end - 1]).toBeLessThan(tops[50] + 300);
  });

  it("滚到底不越界", () => {
    const tops = mixed(100);
    const total = tops[tops.length - 1];
    const r = visibleRangeByOffsets(tops, total - 200, 300, 4);
    expect(r.end).toBe(100);
    expect(r.start).toBeLessThanOrEqual(r.end);
  });

  it("overscan 生效，且被夹在两端", () => {
    const tops = mixed(20);
    // 视口 200px 只盖到第 6 行左右，overscan 10 往上被 0 夹住
    const mid = visibleRangeByOffsets(tops, 0, 200, 10);
    expect(mid.start).toBe(0);
    expect(mid.end).toBe(15);
    // overscan 大到超过总行数时，末尾夹在 total 上
    expect(visibleRangeByOffsets(tops, 0, 200, 100)).toEqual({ start: 0, end: 20 });
  });
});
