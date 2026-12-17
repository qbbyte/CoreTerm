import { describe, expect, it } from "vitest";

import { clearSudo, setSudo, sudoOf } from "./sudo";

describe("sudo 口令（内存）", () => {
  it("记上之后能取回，空串等于清掉", () => {
    setSudo("s1", "hunter2");
    expect(sudoOf("s1")).toBe("hunter2");
    setSudo("s1", "");
    expect(sudoOf("s1")).toBeUndefined();
  });

  it("换行会被去掉：任何情况下都不能把后续内容喂给远端 shell", () => {
    setSudo("s2", "pw\nrm -rf /");
    expect(sudoOf("s2")).toBe("pwrm -rf /");
  });

  it("按会话隔离，清一台不影响另一台", () => {
    setSudo("a", "1");
    setSudo("b", "2");
    clearSudo("a");
    expect(sudoOf("a")).toBeUndefined();
    expect(sudoOf("b")).toBe("2");
    clearSudo();
    expect(sudoOf("b")).toBeUndefined();
  });

  it("没有 id 的调用是空操作，不会在全局记一条", () => {
    setSudo("", "x");
    expect(sudoOf("")).toBeUndefined();
  });
});
