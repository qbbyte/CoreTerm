/**
 * 防火墙：探测与轮询，以及"这个端口放行了吗"的判断。
 *
 * 规则变化比端口更慢（改一次规则通常要 reload），但和端口同一轮刷新最省事：
 * 端口需要它来标"放行 / 未放行"，所以跟着端口面板一起跑，30 秒一轮。
 *
 * 判断口径要保守 —— 只有 ufw / firewalld 这种声明式后端才敢说"未放行"，
 * nftables / iptables 的规则是表达式，认不全就只能说"不知道"，不猜。
 */

import { firewallStatus } from "../api/firewall";
import type { FirewallRule, FirewallStatus, PortPolicy } from "../types";
import { store } from "./state";
import { clearSudo, sudoOf } from "./sudo";

const INTERVAL = 30_000;

/** 预定义服务名 → 端口。ufw 的 `Nginx Full`、firewalld 的 `ssh` 都靠它落到端口上。 */
const SERVICES: Record<string, number[]> = {
  ssh: [22],
  http: [80],
  https: [443],
  "http-alt": [8080],
  domain: [53],
  smtp: [25],
  smtps: [465],
  submission: [587],
  imap: [143],
  imaps: [993],
  pop3: [110],
  pop3s: [995],
  ftp: [21],
  ftps: [990],
  mysql: [3306],
  postgresql: [5432],
  redis: [6379],
  mongodb: [27017],
  "nginx full": [80, 443],
  "nginx http": [80],
  "nginx https": [443],
  "apache full": [80, 443],
  "apache secure": [443],
  samba: [137, 138, 139, 445],
  mdns: [5353],
  ntp: [123],
  dhcpv6: [546, 547],
  "dhcpv6-client": [546],
};

let timer: number | null = null;
let active = false;
let lastId = "";

export function emptyFirewall(): FirewallStatus {
  return {
    backend: "none",
    installed: [],
    active: false,
    defaultIncoming: "",
    defaultOutgoing: "",
    defaultZone: "",
    rules: [],
    needRoot: false,
    truncated: false,
    error: "",
    rawRules: 0,
    note: "",
  };
}

/** 拉一次。没有会话就清空，避免把上一台机器的防火墙挂在当前标签上。 */
export async function refreshFirewall() {
  const local = store.localSessions.some((s) => s.id === store.activeTab);
  const id = local ? "" : store.conn.sessionId;

  if (id !== lastId) {
    // 换机器就把上一台的 sudo 口令丢掉：它是那台机器的口令，不该活到下一次
    clearSudo(lastId);
    lastId = id;
    store.fw = emptyFirewall();
  }
  if (!id) return;

  store.fwLoading = true;
  try {
    const res = await firewallStatus(id, sudoOf(id));
    // 会话可能在请求途中被切走，结果不能落到别的机器上
    if (lastId !== id) return;
    store.fw = res;
  } catch (e) {
    if (lastId === id) store.fw.error = e instanceof Error ? e.message : String(e);
  } finally {
    store.fwLoading = false;
  }
}

async function loop() {
  if (!active) return;
  await refreshFirewall();
  if (!active) return;
  timer = window.setTimeout(() => void loop(), INTERVAL);
}

export function startFirewallPolling() {
  stopFirewallPolling();
  active = true;
  void loop();
}

export function stopFirewallPolling() {
  active = false;
  if (timer !== null) {
    window.clearTimeout(timer);
    timer = null;
  }
}

export function resetFirewall() {
  stopFirewallPolling();
  clearSudo(lastId);
  lastId = "";
  store.fw = emptyFirewall();
  store.fwLoading = false;
}

/** 规则里的一条 target 展开成端口（`80,443/tcp`、`8080`、`Nginx Full`、`80-90`）。 */
export function portsOf(rule: FirewallRule): number[] {
  if (!rule.target && !rule.comment) return [];

  // nft / iptables 的表达式：从原文里捞 dport
  const raw = /(?:--dports?|dport)\s+([0-9,\-\s{}]+)/.exec(rule.comment);
  const text = raw ? raw[1] : rule.target;

  // `Nginx Full` 这种带空格的服务名整体查一次，逐词拆开就查不到了
  const whole = text.trim().toLowerCase().replace(/\s+/g, " ");
  if (!/\d/.test(whole) && SERVICES[whole]) return [...SERVICES[whole]];

  const out: number[] = [];
  for (const piece of text.split(/[,\s{}]+/)) {
    // `22/tcp` 的协议后缀在这里没用，只要端口本身
    const token = piece.trim().split("/")[0];
    if (!token) continue;
    if (/^\d+$/.test(token)) {
      out.push(Number(token));
      continue;
    }
    const range = /^(\d+)-(\d+)$/.exec(token);
    if (range) {
      const from = Number(range[1]);
      const to = Number(range[2]);
      // 区间上限挡一下，别为一个手滑的规则建十万个数字
      if (to >= from && to - from <= 64) {
        for (let p = from; p <= to; p += 1) out.push(p);
      }
      continue;
    }
    const service = SERVICES[token.toLowerCase().replace(/\s+/g, " ")];
    if (service) out.push(...service);
  }
  return out;
}

/** 声明式后端（ufw / firewalld）才敢下"未放行"的结论。 */
function declarative(backend: string) {
  return backend === "ufw" || backend === "firewalld";
}

/**
 * 这个监听端口在防火墙上是什么处境。
 *
 * - `open`：有允许规则且来源不限
 * - `limited`：只对某些网段放行
 * - `blocked`：声明式后端里没有匹配的允许规则，且默认拒绝
 * - `""`：不知道（没数据 / 要 root / 表达式后端认不全）
 */
export function portPolicy(port: number, proto: string, fw: FirewallStatus): PortPolicy {
  if (!fw.active || fw.needRoot || fw.backend === "none") return "";

  const protoOf = proto.replace(/6$/, "");
  let allowedAny = false;
  let allowedSome = false;

  for (const rule of fw.rules) {
    if (!portsOf(rule).includes(port)) continue;
    const action = rule.action.toLowerCase();
    if (action !== "allow" && action !== "limit" && action !== "accept") continue;
    if (rule.proto !== "any" && rule.proto.replace(/6$/, "") !== protoOf) continue;

    const from = rule.from.trim().toLowerCase();
    if (!from || from === "anywhere" || from === "*" || from === "0.0.0.0/0" || from === "::/0") {
      allowedAny = true;
    } else {
      allowedSome = true;
    }
  }

  if (allowedAny) return "open";
  if (allowedSome) return "limited";
  if (!declarative(fw.backend)) return "";

  const policy = fw.defaultIncoming.toLowerCase();
  if (policy === "allow" || policy === "accept") return "open";
  return "blocked";
}
