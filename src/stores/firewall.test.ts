import { describe, expect, it } from "vitest";

import type { FirewallStatus } from "../types";
import { portPolicy, portsOf } from "./firewall";

function fw(patch: Partial<FirewallStatus> = {}): FirewallStatus {
  return {
    backend: "ufw",
    installed: ["ufw"],
    active: true,
    defaultIncoming: "deny",
    defaultOutgoing: "allow",
    defaultZone: "",
    rules: [],
    needRoot: false,
    truncated: false,
    error: "",
    rawRules: 0,
    note: "",
    ...patch,
  };
}

describe("portsOf", () => {
  it("展开逗号、区间与服务名", () => {
    expect(
      portsOf({
        action: "allow",
        target: "80,443/tcp",
        proto: "tcp",
        from: "",
        zone: "",
        comment: "",
      })
    ).toEqual([80, 443]);
    expect(
      portsOf({
        action: "allow",
        target: "9000-9002",
        proto: "tcp",
        from: "",
        zone: "",
        comment: "",
      })
    ).toEqual([9000, 9001, 9002]);
    expect(
      portsOf({
        action: "allow",
        target: "Nginx Full",
        proto: "any",
        from: "",
        zone: "",
        comment: "",
      })
    ).toEqual([80, 443]);
    expect(
      portsOf({ action: "allow", target: "ssh", proto: "any", from: "", zone: "", comment: "" })
    ).toEqual([22]);
  });

  it("从 nft / iptables 的表达式原文里捞端口", () => {
    const rule = {
      action: "allow",
      target: "3306",
      proto: "tcp",
      from: "10.0.0.0/8",
      zone: "",
      comment: "ip saddr 10.0.0.0/8 tcp dport 3306 accept",
    };
    expect(portsOf(rule)).toEqual([3306]);
  });
});

describe("portPolicy", () => {
  const base = fw({
    rules: [
      { action: "allow", target: "22/tcp", proto: "tcp", from: "Anywhere", zone: "", comment: "" },
      {
        action: "allow",
        target: "8080",
        proto: "any",
        from: "192.168.1.0/24",
        zone: "",
        comment: "",
      },
      { action: "deny", target: "6379", proto: "tcp", from: "Anywhere", zone: "", comment: "" },
    ],
  });

  it("来源不限算放行，限定网段算部分放行", () => {
    expect(portPolicy(22, "tcp", base)).toBe("open");
    expect(portPolicy(8080, "tcp", base)).toBe("limited");
  });

  it("默认拒绝且没有匹配规则算未放行", () => {
    expect(portPolicy(9090, "tcp", base)).toBe("blocked");
  });

  it("默认放行时没规则也算放行", () => {
    expect(portPolicy(9090, "tcp", fw({ defaultIncoming: "allow" }))).toBe("open");
  });

  it("要 root、没启用、没后端时一律不猜", () => {
    expect(portPolicy(22, "tcp", fw({ needRoot: true }))).toBe("");
    expect(portPolicy(22, "tcp", fw({ active: false }))).toBe("");
    expect(portPolicy(22, "tcp", fw({ backend: "none" }))).toBe("");
  });

  it("表达式后端只认白名单，不轻易说未放行", () => {
    const nft = fw({
      backend: "nftables",
      rules: [
        {
          action: "allow",
          target: "22",
          proto: "tcp",
          from: "",
          zone: "",
          comment: "tcp dport 22 accept",
        },
      ],
    });
    expect(portPolicy(22, "tcp", nft)).toBe("open");
    expect(portPolicy(9090, "tcp", nft)).toBe("");
  });
});
