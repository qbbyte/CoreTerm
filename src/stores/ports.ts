/**
 * 端口占用：扫描与轮询。
 *
 * 只在端口面板可见时跑。端口变化很慢（部署、重启服务才变），
 * 所以进面板拉一次、之后 10 秒一轮，比资源监控的 2 秒松得多。
 */

import { portList } from "../api/ports";
import { store } from "./state";
import { clearSudo, sudoOf } from "./sudo";

const INTERVAL = 10_000;

let timer: number | null = null;
let active = false;
let lastId = "";

/** 拉一次。没有会话就清空，避免显示上一台机器的端口。 */
export async function refreshPorts() {
  // 本地终端没有远端可扫：按"没有会话"处理，复用下面的清空逻辑
  const local = store.localSessions.some((s) => s.id === store.activeTab);
  const id = local ? "" : store.conn.sessionId;

  if (id !== lastId) {
    // 与防火墙同步：换机器先丢掉旧机器的 sudo 口令
    clearSudo(lastId);
    lastId = id;
    store.ports.entries = [];
    store.ports.source = "";
    store.ports.limited = false;
    store.ports.error = "";
  }

  if (!id) {
    store.ports.entries = [];
    return;
  }

  store.ports.loading = true;
  try {
    const res = await portList(id, sudoOf(id));
    store.ports.entries = res.entries;
    store.ports.source = res.source;
    store.ports.limited = res.limited;
    store.ports.error = res.error;
  } catch (e) {
    store.ports.error = e instanceof Error ? e.message : String(e);
  } finally {
    store.ports.loading = false;
  }
}

async function loop() {
  if (!active) return;
  await refreshPorts();
  if (!active) return;
  timer = window.setTimeout(() => void loop(), INTERVAL);
}

export function startPortPolling() {
  stopPortPolling();
  active = true;
  void loop();
}

export function stopPortPolling() {
  active = false;
  if (timer !== null) {
    window.clearTimeout(timer);
    timer = null;
  }
}

export function resetPorts() {
  stopPortPolling();
  clearSudo(lastId);
  lastId = "";
  store.ports.entries = [];
  store.ports.source = "";
  store.ports.limited = false;
  store.ports.error = "";
  store.ports.loading = false;
}
