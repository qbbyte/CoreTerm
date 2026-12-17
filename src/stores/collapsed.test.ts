/**
 * 收起的目录路径怎么读写。
 *
 * 这里只测持久化那层：脏数据能不能挡在外面、两份会不会互相覆盖。
 * 折叠本身（Set 的增删、剪枝）在 useCollapsedGroups 里，逻辑直白到没什么可断言的。
 */

import { beforeEach, describe, expect, it } from "vitest";
import { readCollapsedGroups, writeCollapsedGroups } from "./persist";

/** 测试环境是 node，没有 localStorage，给一个够用的内存版 */
class MemStorage {
  private m = new Map<string, string>();
  getItem(k: string) {
    return this.m.has(k) ? (this.m.get(k) as string) : null;
  }
  setItem(k: string, v: string) {
    this.m.set(k, String(v));
  }
  removeItem(k: string) {
    this.m.delete(k);
  }
  clear() {
    this.m.clear();
  }
  key(i: number) {
    return [...this.m.keys()][i] ?? null;
  }
  get length() {
    return this.m.size;
  }
}

beforeEach(() => {
  globalThis.localStorage = new MemStorage() as unknown as Storage;
});

describe("collapsedGroups", () => {
  it("没存过时两份都是空", () => {
    expect(readCollapsedGroups()).toEqual({ board: [], tree: [] });
  });

  it("挡掉脏数据并去重", () => {
    localStorage.setItem(
      "coreterm.collapsedGroups",
      JSON.stringify({ board: ["生产", 1, null, "", "生产", "预发/华北"], tree: "不是数组" })
    );
    expect(readCollapsedGroups()).toEqual({ board: ["生产", "预发/华北"], tree: [] });
  });

  it("整份结构不对时回落成空", () => {
    localStorage.setItem("coreterm.collapsedGroups", "[]");
    expect(readCollapsedGroups()).toEqual({ board: [], tree: [] });
    localStorage.setItem("coreterm.collapsedGroups", "不是 JSON");
    expect(readCollapsedGroups()).toEqual({ board: [], tree: [] });
  });

  it("写一份不会抹掉另一份", () => {
    writeCollapsedGroups({ board: ["生产"], tree: ["__recent__"] });
    // 模拟两个界面各自读改写：只动自己那一半
    const all = readCollapsedGroups();
    all.tree = ["归档"];
    writeCollapsedGroups(all);
    expect(readCollapsedGroups()).toEqual({ board: ["生产"], tree: ["归档"] });
  });
});
