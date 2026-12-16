/**
 * 资源监控：采样与轮询。
 *
 * 轮询只在资源面板可见时跑（由 `SysPanel` 挂载/卸载控制），面板一关就停，
 * 远端那边不会持续 fork 进程。用链式 `setTimeout` 而不是 `setInterval`：
 * 链路慢时下一个请求会等上一个回来，不会堆在一起。
 */

import { sysmonSnapshot } from "../api/sysmon";
import { store } from "./state";

/** 采样间隔：够看出抖动，又不至于让远端每秒跑一次 ps / df */
const INTERVAL = 2000;

/** 窗口不可见（最小化 / 被遮挡）时的采样间隔：面板看不见，没必要每 2 秒
 *  去远端跑一遍 ps / df —— 降到 15 秒一次，既保留折线连续性也省远端进程与电量 */
const HIDDEN_INTERVAL = 15000;

/** 折线保留的点数：2 秒一个点，60 个正好 2 分钟 */
const HIST = 60;

let timer: number | null = null;
/** 轮询开关，卸载时置 false 让链式循环自然结束 */
let active = false;
/** 上一次采样的会话 id，切标签时用来判断要不要先清空旧读数 */
let lastId = "";

/** 定长入队：超过 HIST 就丢掉最旧的 */
function push(arr: number[], v: number): number[] {
  const next = [...arr, v];
  return next.length > HIST ? next.slice(next.length - HIST) : next;
}

function clearHist() {
  store.sys.netRxHist = [];
  store.sys.netTxHist = [];
}

async function sampleOnce() {
  const id = store.conn.sessionId;

  // 换了会话（切标签 / 重连），旧读数已经不属于这台机器
  if (id !== lastId) {
    store.sys.stats = null;
    store.sys.error = "";
    clearHist();
    lastId = id;
  }

  if (!id) {
    store.sys.stats = null;
    return;
  }

  try {
    const s = await sysmonSnapshot(id);
    store.sys.stats = s;
    store.sys.error = "";
    if (s.supported) {
      store.sys.netRxHist = push(store.sys.netRxHist, s.netRx);
      store.sys.netTxHist = push(store.sys.netTxHist, s.netTx);
    }
  } catch (e) {
    // 断线瞬间采样必然失败，保留上一次读数比清空更有用
    store.sys.error = e instanceof Error ? e.message : String(e);
  }
}

/** 窗口重新可见时立刻补采一次，不用干等下一个慢节奏定时器 */
function onVisibilityChange() {
  if (document.hidden || !active) return;
  // timer 为 null 说明正有一次采样在路上，它结束后会按正常节奏排下一次
  if (timer !== null) {
    window.clearTimeout(timer);
    timer = null;
    void loop();
  }
}

async function loop() {
  if (!active) return;
  // 最小化或被遮挡时跳过采样，只留慢节奏的保活采样
  const hidden = document.visibilityState === "hidden";
  if (!hidden) await sampleOnce();
  if (!active) return;
  timer = window.setTimeout(() => void loop(), hidden ? HIDDEN_INTERVAL : INTERVAL);
}

/** 开始轮询：立即采一次，之后每 2 秒一次（窗口不可见时降到 15 秒）。 */
export function startSampling() {
  stopSampling();
  // 本地终端没有远端 /proc：面板照常能打开，但不该发采样请求
  if (store.localSessions.some((s) => s.id === store.activeTab)) {
    clearSysStats();
    return;
  }
  active = true;
  document.addEventListener("visibilitychange", onVisibilityChange);
  void loop();
}

export function stopSampling() {
  active = false;
  document.removeEventListener("visibilitychange", onVisibilityChange);
  if (timer !== null) {
    window.clearTimeout(timer);
    timer = null;
  }
}

/** 切标签时清掉上一台机器的读数，避免状态栏显示错机器的数字。不停轮询。 */
export function clearSysStats() {
  lastId = "";
  store.sys.stats = null;
  store.sys.error = "";
  clearHist();
}

/** 会话断开时清空并停轮询，状态栏的迷你指标随之消失。 */
export function resetSysmon() {
  stopSampling();
  clearSysStats();
}

/** 展开右侧面板并切到监控页，供状态栏点击入口复用。 */
export function openSysPanel() {
  store.ui.toolTab = "sys";
  store.ui.toolOpen = true;
}

/** 百分比取整用于展示，避免 12.34% 这种噪声。 */
export function pctOf(used: number, total: number) {
  if (!total) return 0;
  return Math.min(100, Math.max(0, (used / total) * 100));
}
