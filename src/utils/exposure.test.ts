/**
 * 暴露面摘要的分桶与高危判定。
 *
 * 用假的 PortEntry + 假的策略函数，覆盖四种放行处境、通配 / 本地监听的区别、
 * 以及 v4/v6 双栈同一端口只算一次的处理。
 */

import { describe, expect, it } from "vitest";
import { isWildcard, summarizeExposure } from "./exposure";
import type { PortEntry, PortPolicy } from "../types";

function port(p: Partial<PortEntry> & { port: number }): PortEntry {
  return {
    proto: "tcp",
    addr: "*",
    state: "LISTEN",
    pid: 1,
    process: "svc",
    ...p,
  } as PortEntry;
}

const always = (policy: PortPolicy) => () => policy;

describe("summarizeExposure", () => {
  it("空列表时全是 0", () => {
    expect(summarizeExposure([], always("open"))).toEqual({
      total: 0,
      open: 0,
      limited: 0,
      blocked: 0,
      unknown: 0,
      risky: [],
    });
  });

  it("按策略分桶，认不出的进 unknown 而不是 blocked", () => {
    const list = [port({ port: 22 }), port({ port: 80 }), port({ port: 53 }), port({ port: 9000 })];
    const policies = new Map<number, PortPolicy>([
      [22, "open"],
      [80, "limited"],
      [53, "blocked"],
      [9000, ""],
    ]);
    const s = summarizeExposure(list, (p) => policies.get(p.port) ?? "");
    expect(s).toMatchObject({ total: 4, open: 1, limited: 1, blocked: 1, unknown: 1 });
  });

  it("通配 + 放行 + 敏感端口才算高危", () => {
    const list = [
      port({ port: 6379 }),
      port({ port: 8080 }),
      port({ port: 3306, addr: "127.0.0.1" }),
    ];
    const s = summarizeExposure(list, always("open"));
    expect(s.risky.map((p) => p.port)).toEqual([6379]);
  });

  it("没放行就不算高危，哪怕端口敏感", () => {
    const list = [port({ port: 22 })];
    expect(summarizeExposure(list, always("limited")).risky).toEqual([]);
    expect(summarizeExposure(list, always("blocked")).risky).toEqual([]);
    expect(summarizeExposure(list, always("")).risky).toEqual([]);
  });

  it("v4 / v6 双栈同一端口只算一个洞", () => {
    const list = [port({ port: 22, proto: "tcp" }), port({ port: 22, proto: "tcp6" })];
    const s = summarizeExposure(list, always("open"));
    expect(s.total).toBe(2);
    expect(s.open).toBe(2);
    expect(s.risky).toHaveLength(1);
  });

  it("通配地址的识别", () => {
    expect(isWildcard("*")).toBe(true);
    expect(isWildcard(" * ")).toBe(true);
    expect(isWildcard("127.0.0.1")).toBe(false);
    expect(isWildcard("10.0.0.5")).toBe(false);
  });
});
