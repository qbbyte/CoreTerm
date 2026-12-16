import { describe, expect, it } from "vitest";

import type { TransferTask } from "../types";
import { canRetryTask, labelOf, moveBefore, pairTransferSources, pctOf } from "./transfer";

function task(patch: Partial<TransferTask>): TransferTask {
  return {
    id: "t",
    name: "dist",
    dir: "up",
    target: "/var/www",
    size: 100,
    transferred: 0,
    files: 1,
    doneFiles: 0,
    speed: 0,
    status: "running",
    ...patch,
  };
}

describe("pctOf", () => {
  it("按已传字节算百分比并四舍五入", () => {
    expect(pctOf(task({ size: 200, transferred: 50 }))).toBe(25);
    expect(pctOf(task({ size: 300, transferred: 100 }))).toBe(33);
    expect(pctOf(task({ size: 300, transferred: 2 }))).toBe(1);
  });

  it("完成态固定 100，哪怕字节数没对齐", () => {
    // 远端报的 size 常常比实际写入的多一点，按比例算会停在 99%
    expect(pctOf(task({ size: 1000, transferred: 990, status: "done" }))).toBe(100);
  });

  it("服务端没给大小时不假装有进度", () => {
    expect(pctOf(task({ size: 0, transferred: 0 }))).toBe(0);
    expect(pctOf(task({ size: 0, transferred: 4096 }))).toBe(0);
  });

  it("超过总量时夹在 100", () => {
    expect(pctOf(task({ size: 100, transferred: 250 }))).toBe(100);
  });
});

describe("labelOf", () => {
  it("进行中不显示标签", () => {
    expect(labelOf("running")).toBe("");
  });

  it("结束态给中文标签", () => {
    expect(labelOf("done")).toBe("完成");
    expect(labelOf("failed")).toBe("失败");
    expect(labelOf("cancelled")).toBe("已取消");
    expect(labelOf("paused")).toBe("已暂停");
    expect(labelOf("interrupted")).toBe("已中断");
    expect(labelOf("running")).toBe("");
  });
});

describe("canRetryTask", () => {
  it("失败、取消或中断且保留原始参数的任务可重试", () => {
    expect(canRetryTask("failed", true)).toBe(true);
    expect(canRetryTask("cancelled", true)).toBe(true);
    expect(canRetryTask("interrupted", true)).toBe(true);
    expect(canRetryTask("paused", true)).toBe(false);
    expect(canRetryTask("running", true)).toBe(false);
    expect(canRetryTask("done", true)).toBe(false);
    expect(canRetryTask("failed", false)).toBe(false);
    expect(canRetryTask("interrupted", false)).toBe(false);
  });
});

describe("moveBefore", () => {
  const list = [{ id: "a" }, { id: "b" }, { id: "c" }];
  it("向后移动时插到目标前面", () => {
    expect(moveBefore(list, "a", "c").map((x) => x.id)).toEqual(["b", "a", "c"]);
  });
  it("向前移动时插到目标前面", () => {
    expect(moveBefore(list, "c", "a").map((x) => x.id)).toEqual(["c", "a", "b"]);
  });
  it("相同或缺失的 id 原样返回", () => {
    expect(moveBefore(list, "a", "a")).toBe(list);
    expect(moveBefore(list, "x", "a")).toBe(list);
    expect(moveBefore(list, "a", "x")).toBe(list);
  });
});

describe("pairTransferSources", () => {
  it("按顺序把来源与任务 id 配对", () => {
    expect(pairTransferSources(["a.txt", "b.txt"], ["t1", "t2"])).toEqual([
      { tid: "t1", source: "a.txt" },
      { tid: "t2", source: "b.txt" },
    ]);
  });

  it("数量对不上时只保留能配上的项", () => {
    expect(pairTransferSources(["a.txt", "b.txt"], ["t1"])).toEqual([
      { tid: "t1", source: "a.txt" },
    ]);
    expect(pairTransferSources(["a.txt"], ["t1", "t2"])).toEqual([{ tid: "t1", source: "a.txt" }]);
  });

  it("空来源不登记，避免重试时发出空路径", () => {
    expect(pairTransferSources(["", "b.txt"], ["t1", "t2"])).toEqual([
      { tid: "t2", source: "b.txt" },
    ]);
  });
});
