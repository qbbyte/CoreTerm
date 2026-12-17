import { describe, expect, it } from "vitest";

import { groupPalette, PALETTE_HOST_MAX, paletteScore, rankPalette } from "./palette";

interface Row {
  title: string;
  sub: string;
  group: string;
  id: string;
}

const row = (id: string, title: string, group = "主机", sub = ""): Row => ({
  id,
  title,
  sub,
  group,
});

describe("paletteScore", () => {
  it("标题前缀最优先，其次包含，最后才是副标题", () => {
    expect(paletteScore("web-01", "", "web")).toBe(0);
    expect(paletteScore("my-web", "", "web")).toBe(1);
    expect(paletteScore("db-01", "web 组的库", "web")).toBe(2);
    expect(paletteScore("db-01", "10.0.0.1", "web")).toBe(-1);
  });

  it("大小写不敏感", () => {
    expect(paletteScore("Web-01", "Prod", "web")).toBe(0);
    expect(paletteScore("web-01", "Prod", "prod")).toBe(2);
  });
});

describe("rankPalette", () => {
  it("空查询原样返回，不动顺序", () => {
    const rows = [row("a", "b"), row("b", "a")];
    expect(rankPalette(rows, "   ").map((r) => r.id)).toEqual(["a", "b"]);
  });

  it("按分数排序，同分保持入参顺序", () => {
    const rows = [row("mid", "my-web"), row("tail", "db", "主机", "web 组"), row("head", "web-01")];
    expect(rankPalette(rows, "web").map((r) => r.id)).toEqual(["head", "mid", "tail"]);
  });

  it("主机限流，其它组不受影响", () => {
    const rows = [
      ...Array.from({ length: PALETTE_HOST_MAX + 5 }, (_, i) => row(`h${i}`, `srv-${i}-web`)),
      row("act", "web 动作", "动作"),
    ];
    const out = rankPalette(rows, "web");
    expect(out.filter((r) => r.group === "主机")).toHaveLength(PALETTE_HOST_MAX);
    // 动作组那一条虽然排最后，但要留下 —— 限流只砍主机
    expect(out.map((r) => r.id)).toContain("act");
  });

  it("限流条数可传，0 表示这台都不要", () => {
    expect(rankPalette([row("a", "web")], "web", 0)).toHaveLength(0);
  });
});

describe("groupPalette", () => {
  it("相邻同组合并，跨组切开", () => {
    const rows = [row("a", "x", "动作"), row("b", "y", "动作"), row("c", "z", "标签")];
    expect(groupPalette(rows)).toEqual([
      { group: "动作", start: 0, count: 2 },
      { group: "标签", start: 2, count: 1 },
    ]);
  });

  it("同组不相邻时各算一段，不合并", () => {
    const rows = [row("a", "x", "动作"), row("b", "y", "标签"), row("c", "z", "动作")];
    expect(groupPalette(rows).map((g) => [g.group, g.start])).toEqual([
      ["动作", 0],
      ["标签", 1],
      ["动作", 2],
    ]);
  });

  it("空列表返回空", () => {
    expect(groupPalette([])).toEqual([]);
  });
});
