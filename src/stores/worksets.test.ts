import { beforeEach, describe, expect, it, vi } from "vitest";

/** vitest 环境是 node，没有 localStorage；用内存版顶上，和 collapsed.test.ts 一致 */
class MemStorage {
  private map = new Map<string, string>();
  getItem(k: string) {
    return this.map.has(k) ? this.map.get(k)! : null;
  }
  setItem(k: string, v: string) {
    this.map.set(k, String(v));
  }
  removeItem(k: string) {
    this.map.delete(k);
  }
  clear() {
    this.map.clear();
  }
}

const KEY = "coreterm.worksets";

beforeEach(() => {
  vi.stubGlobal("localStorage", new MemStorage());
});

async function load() {
  vi.resetModules();
  return import("./persist");
}

describe("工作集落盘", () => {
  it("脏数据逐条丢：缺 id / 缺名字 / 没成员都不留", async () => {
    localStorage.setItem(
      KEY,
      JSON.stringify([
        { id: "a", name: "生产", sessionIds: ["s1", "s2"] },
        { id: "", name: "没有 id", sessionIds: ["s1"] },
        { id: "b", name: "", sessionIds: ["s1"] },
        { id: "c", name: "空成员", sessionIds: [] },
        { id: "d", name: "成员类型不对", sessionIds: ["s1", 3, null] },
        "不是对象",
        null,
      ])
    );
    const { readWorksets } = await load();
    const got = readWorksets();
    expect(got.map((w) => w.id)).toEqual(["a", "d"]);
    expect(got[1].sessionIds).toEqual(["s1"]);
  });

  it("成员去重，并卡在 40 台上限", async () => {
    const many = Array.from({ length: 60 }, (_, i) => `s${i}`);
    localStorage.setItem(
      KEY,
      JSON.stringify([{ id: "a", name: "多", sessionIds: [...many, "s0"] }])
    );
    const { readWorksets, WORKSET_MAX } = await load();
    const [ws] = readWorksets();
    expect(ws.sessionIds.length).toBe(WORKSET_MAX);
    expect(new Set(ws.sessionIds).size).toBe(WORKSET_MAX);
  });

  it("坏 JSON 当成空列表，不抛", async () => {
    localStorage.setItem(KEY, "{不是 json");
    const { readWorksets } = await load();
    expect(readWorksets()).toEqual([]);
  });
});
