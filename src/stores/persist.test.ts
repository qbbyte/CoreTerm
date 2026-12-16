import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { readTransfers, readWorkspace } from "./persist";

/** node 环境没有 localStorage，用最小实现顶一下：测试只关心解析与校验 */
function stubStorage(entries: Record<string, string>) {
  const map = new Map(Object.entries(entries));
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: (k: string) => map.get(k) ?? null,
      setItem: (k: string, v: string) => void map.set(k, v),
      removeItem: (k: string) => void map.delete(k),
      clear: () => map.clear(),
    },
  });
}

const KEY = "coreterm.workspace";

describe("readWorkspace", () => {
  beforeEach(() => stubStorage({}));
  afterEach(() => {
    // 避免污染同进程里的其它测试
    Reflect.deleteProperty(globalThis, "localStorage");
  });

  it("没存过就是没有工作区", () => {
    expect(readWorkspace()).toBeNull();
  });

  it("坏 JSON 不该让启动挂掉", () => {
    stubStorage({ [KEY]: "{不是 json" });
    expect(readWorkspace()).toBeNull();
  });

  it("脏标签逐条丢弃，好的照常留下", () => {
    stubStorage({
      [KEY]: JSON.stringify({
        tabs: [
          { id: "a", kind: "ssh" },
          { id: "", kind: "ssh" },
          { id: "b", kind: "wat" },
          { id: "c", kind: "local", shell: "pwsh", name: "PowerShell" },
          "不是对象",
          null,
        ],
        activeTab: "a",
        splits: { a: "row", x: "diagonal" },
        workView: "terminal",
      }),
    });
    const ws = readWorkspace();
    expect(ws?.tabs).toEqual([
      { id: "a", kind: "ssh", shell: "", name: "" },
      { id: "c", kind: "local", shell: "pwsh", name: "PowerShell" },
    ]);
    // 不认识的方向直接丢掉，免得渲染出第三种分屏
    expect(ws?.splits).toEqual({ a: "row" });
  });

  it("不认识的页面回落终端页", () => {
    stubStorage({
      [KEY]: JSON.stringify({ tabs: [], activeTab: "", splits: {}, workView: "外星页" }),
    });
    expect(readWorkspace()?.workView).toBe("terminal");
  });
});

describe("readTransfers", () => {
  const TKEY = "coreterm.transfers";
  beforeEach(() => stubStorage({}));
  afterEach(() => {
    Reflect.deleteProperty(globalThis, "localStorage");
  });

  it("保留已取消状态，运行中 / 暂停转成已中断", () => {
    stubStorage({
      [TKEY]: JSON.stringify([
        {
          id: "a",
          name: "a.txt",
          dir: "up",
          target: "/tmp",
          size: 10,
          transferred: 3,
          files: 1,
          doneFiles: 0,
          speed: 0,
          status: "cancelled",
          limit: 1048576,
          failedFiles: [
            { name: "sub/a.txt", error: "拒绝访问", source: "/tmp/a.txt", targetDir: "/srv" },
          ],
        },
        {
          id: "b",
          name: "b.txt",
          dir: "down",
          target: "/home",
          size: 20,
          transferred: 0,
          files: 1,
          doneFiles: 0,
          speed: 0,
          status: "running",
        },
        {
          id: "c",
          name: "c.txt",
          dir: "down",
          target: "/home",
          size: 20,
          transferred: 0,
          files: 1,
          doneFiles: 0,
          speed: 0,
          status: "paused",
        },
        { id: "bad", status: "failed" },
      ]),
    });
    const list = readTransfers();
    expect(list.map((t) => [t.id, t.status])).toEqual([
      ["a", "cancelled"],
      ["b", "interrupted"],
      ["c", "interrupted"],
    ]);
    // 速度不落盘，读回来一律是 0
    expect(list.every((t) => t.speed === 0)).toBe(true);
    expect(list[0].limit).toBe(1048576);
    expect(list[0].failedFiles).toEqual([
      { name: "sub/a.txt", error: "拒绝访问", source: "/tmp/a.txt", targetDir: "/srv" },
    ]);
  });
});
