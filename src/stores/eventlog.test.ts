import { beforeEach, describe, expect, it, vi } from "vitest";

/**
 * 节点环境没有 localStorage，这里用一张 Map 顶替。
 * `persist` 只在调用时读它，所以 lift 到模块级 stub 即可。
 */
const mem = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (k: string) => mem.get(k) ?? null,
  setItem: (k: string, v: string) => void mem.set(k, v),
  removeItem: (k: string) => void mem.delete(k),
});

const { LOG_LIMIT, readLogs, writeLogs } = await import("./persist");

function row(id: number) {
  return { id, at: 1_700_000_000_000 + id, level: "info" as const, scope: "连接", text: `e${id}` };
}

describe("事件日志落盘", () => {
  beforeEach(() => mem.clear());

  it("存进去能原样读回来", () => {
    writeLogs([row(1), row(2)]);
    expect(readLogs().map((e) => e.text)).toEqual(["e1", "e2"]);
  });

  it("超过上限只留最新的，且是尾部而不是头部", () => {
    writeLogs(Array.from({ length: LOG_LIMIT + 120 }, (_, i) => row(i + 1)));
    const got = readLogs();
    expect(got).toHaveLength(LOG_LIMIT);
    expect(got[got.length - 1].id).toBe(LOG_LIMIT + 120);
    expect(got[0].id).toBe(121);
  });

  it("脏数据逐条丢弃，不炸整个面板", () => {
    mem.set(
      "coreterm.logs",
      JSON.stringify([row(1), { id: 2 }, { ...row(3), level: "fatal" }, "x"])
    );
    expect(readLogs().map((e) => e.id)).toEqual([1]);
  });

  it("存档不是数组时退回空列表", () => {
    mem.set("coreterm.logs", JSON.stringify({ oops: true }));
    expect(readLogs()).toEqual([]);
  });
});
