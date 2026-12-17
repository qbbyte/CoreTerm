/**
 * 暴露面摘要：这台机器对外到底露了多少。
 *
 * 端口页一行一个监听端口，行尾一颗「放行 / 仅特定来源 / 未放行 / 不知道」的点；
 * 想知道「总共有几个洞朝着外网开」只能自己数，这里把它数出来。
 *
 * 口径必须延续原来的保守原则（见 stores/firewall.ts 的 portPolicy）：
 * 只有 ufw / firewalld 这种声明式后端才敢说「未放行」，nftables / iptables 的
 * 规则是表达式，认不全就只能是「不知道」——不能并进「未放行」里凑数。
 *
 * 判断「是否对外」只看监听地址：`*`（通配，0.0.0.0 与 :: 在采集时已归并）算对外，
 * 绑在 127.0.0.1 / 内网 IP 上的不算 —— 哪怕防火墙放行，也只有本机或内网能碰到。
 *
 * 这个函数不 import store：策略由调用方传进来（`portPolicy(port, proto, fw)`），
 * 保持 utils 不反向依赖 stores，也方便直接拿假数据断言。
 */

import type { PortEntry, PortPolicy } from "../types";

/**
 * 「一看就该问一句」的端口：远程管理、数据库、缓存、注册中心这些
 * 一旦通配放行就等于把门开着。仅用于摘要里的提示，不参与任何拦截。
 */
const SENSITIVE = new Set([
  21, // ftp
  22, // ssh
  23, // telnet
  25, // smtp
  111, // rpcbind
  445, // smb
  1433, // mssql
  2375, // docker（未加密的 remote api）
  2376, // docker tls
  3306, // mysql
  3389, // rdp
  5432, // postgres
  5900, // vnc
  6379, // redis
  9200, // elasticsearch
  9300, // elasticsearch transport
  11211, // memcached
  27017, // mongodb
]);

export interface ExposureSummary {
  total: number;
  open: number;
  limited: number;
  blocked: number;
  unknown: number;
  /** 通配监听 + 放行 + 敏感端口，按端口去重（v4 / v6 双栈只算一个洞） */
  risky: PortEntry[];
}

/** 通配监听才算「对外」：采集时 0.0.0.0 与 :: 已经归成 `*` */
export function isWildcard(addr: string): boolean {
  return addr.trim() === "*";
}

export function summarizeExposure(
  ports: PortEntry[],
  policyOf: (p: PortEntry) => PortPolicy
): ExposureSummary {
  const out: ExposureSummary = {
    total: ports.length,
    open: 0,
    limited: 0,
    blocked: 0,
    unknown: 0,
    risky: [],
  };
  const seen = new Set<number>();

  for (const p of ports) {
    const policy = policyOf(p);
    if (policy === "open") out.open += 1;
    else if (policy === "limited") out.limited += 1;
    else if (policy === "blocked") out.blocked += 1;
    else out.unknown += 1;

    if (policy !== "open" || !isWildcard(p.addr) || !SENSITIVE.has(p.port)) continue;
    if (seen.has(p.port)) continue;
    seen.add(p.port);
    out.risky.push(p);
  }

  return out;
}
