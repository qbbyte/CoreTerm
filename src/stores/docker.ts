/**
 * 容器：列 Docker 容器、看日志尾巴。
 *
 * 进页面拉一次，之后手动刷新 —— 容器列表不是监控项，轮询只会白跑 `docker ps`。
 *
 * ⚠ 状态放在模块里而不是全局 `store`：只有「容器」这一页读它。
 * 日志按容器名缓存在一个 Map 里，切来切去看同一个容器不用重拉。
 */

import { reactive, ref } from "vue";

import { dockerList, dockerLogs } from "../api/docker";
import { store } from "./state";
import { errText } from "../utils/error";
import type { ContainerList } from "../types";

export const containers = ref<ContainerList | null>(null);
export const containersLoading = ref(false);
export const containersError = ref("");

/** 容器名 → 日志正文 / 是否在拉 / 报错 */
export const dockerLogsCache = reactive(
  new Map<string, { text: string; loading: boolean; error: string }>()
);

let lastId = "";

export async function refreshContainers() {
  const local = store.localSessions.some((s) => s.id === store.activeTab);
  const id = local ? "" : store.conn.sessionId;

  if (id !== lastId) {
    lastId = id;
    containers.value = null;
    containersError.value = "";
    dockerLogsCache.clear();
  }
  if (!id) return;

  containersLoading.value = true;
  containersError.value = "";
  try {
    const res = await dockerList(id);
    if (lastId !== id) return;
    containers.value = res;
  } catch (e) {
    if (lastId === id) containersError.value = errText(e, "读取容器列表失败");
  } finally {
    containersLoading.value = false;
  }
}

/** 拉一个容器的日志尾巴。已经拉到的不重复拉（除非 force）。 */
export async function loadContainerLogs(name: string, force = false) {
  const id = store.conn.sessionId;
  if (!id) return;
  const hit = dockerLogsCache.get(name);
  if (hit && !force && (hit.loading || hit.text)) return;
  dockerLogsCache.set(name, { text: hit?.text ?? "", loading: true, error: "" });
  try {
    const text = await dockerLogs(id, name, 200);
    if (store.conn.sessionId !== id) return;
    dockerLogsCache.set(name, { text, loading: false, error: "" });
  } catch (e) {
    dockerLogsCache.set(name, {
      text: "",
      loading: false,
      error: errText(e, "读取日志失败"),
    });
  }
}

export function resetContainers() {
  lastId = "";
  containers.value = null;
  containersLoading.value = false;
  containersError.value = "";
  dockerLogsCache.clear();
}
