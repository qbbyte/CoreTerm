import { describe, expect, it } from "vitest";

import { parseQuickTarget } from "./quickconnect";

describe("parseQuickTarget", () => {
  it("解析 user@host 并补默认端口", () => {
    expect(parseQuickTarget("root@10.0.0.8")).toEqual({
      ok: true,
      target: { user: "root", host: "10.0.0.8", port: 22 },
    });
  });

  it("带端口、ssh:// 前缀与末尾斜杠都能吃下", () => {
    expect(parseQuickTarget("  ssh://ops@example.com:2222/  ")).toEqual({
      ok: true,
      target: { user: "ops", host: "example.com", port: 2222 },
    });
  });

  it("IPv6 必须带方括号，端口写在括号外", () => {
    expect(parseQuickTarget("root@[::1]:2200")).toEqual({
      ok: true,
      target: { user: "root", host: "::1", port: 2200 },
    });
    // 不带方括号时无法区分端口与地址本体
    expect(parseQuickTarget("root@::1:2200").ok).toBe(false);
  });

  it("缺用户名 / 缺主机 / 空输入都给出可读提示", () => {
    for (const raw of ["", "   ", "10.0.0.8", "@10.0.0.8", "root@"]) {
      const r = parseQuickTarget(raw);
      expect(r.ok).toBe(false);
      if (!r.ok) expect(r.error.length).toBeGreaterThan(0);
    }
  });

  it("端口越界或不是数字直接拒绝", () => {
    for (const raw of ["root@a:0", "root@a:65536", "root@a:22x", "root@a:"]) {
      expect(parseQuickTarget(raw).ok).toBe(false);
    }
  });

  it("地址里带空格或斜杠的路径不被当成主机", () => {
    expect(parseQuickTarget("root@host name").ok).toBe(false);
    expect(parseQuickTarget("root@a/b").ok).toBe(false);
  });
});
