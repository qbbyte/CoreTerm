/**
 * 体检：进面板扫一次，之后手动重扫（不轮询）。
 *
 * 为什么不轮询：这四项都是「按天变」的东西，每 10 秒跑一遍 `systemctl --failed`
 * 白费远端 CPU，也让人误以为它是实时监控。要看实时负载去「监控」页。
 *
 * 状态放在模块里而不是全局 `store`：只有一个页面读它，没必要挤进那个单例。
 */

import { ref } from "vue";

import { checkupScan } from "../api/checkup";
import { store } from "./state";
import { errText } from "../utils/error";
import type { Checkup } from "../types";

export const checkup = ref<Checkup | null>(null);
export const checkupLoading = ref(false);
export const checkupError = ref("");
/** 面板可见性：切走就停，回来重扫一次可能已经过时了，交给挂载时机 */
let lastId = "";

export async function refreshCheckup() {
  const local = store.localSessions.some((s) => s.id === store.activeTab);
  const id = local ? "" : store.conn.sessionId;

  if (id !== lastId) {
    lastId = id;
    checkup.value = null;
    checkupError.value = "";
  }
  if (!id) return;

  checkupLoading.value = true;
  checkupError.value = "";
  try {
    const res = await checkupScan(id);
    // 会话可能在请求途中被切走，结果不能落到别的机器上
    if (lastId !== id) return;
    checkup.value = res;
  } catch (e) {
    if (lastId === id) checkupError.value = errText(e, "体检失败");
  } finally {
    checkupLoading.value = false;
  }
}

export function resetCheckup() {
  lastId = "";
  checkup.value = null;
  checkupError.value = "";
  checkupLoading.value = false;
}
