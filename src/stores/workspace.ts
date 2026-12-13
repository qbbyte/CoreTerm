/**
 * 工作区恢复：把上次退出时开着的标签、顺序、分屏、所在页面捡回来。
 *
 * 只恢复「布局」——终端输出与滚动位置不存：那是每个终端几百 KB 的序列化数据，
 * 恢复出来还必须跟编码设置、主题对上，收益远小于成本；真正要回看历史用会话日志。
 *
 * 恢复动作放在 `loadSessions()` 之后：SSH 标签要按会话 id 找回配置，会话还没读到
 * 就会全部被当成「已删除」。
 */

import { watch } from "vue";

import type { LocalShellOption, SessionMeta } from "../types";
import { readWorkspace, writeWorkspace, type WorkspaceState, type WorkspaceTab } from "./persist";
import { createLocalSession, openSession, selectTab } from "./session";
import { store } from "./state";

/** 落盘防抖：拖分屏、切标签会连发多次，攒一下再写 */
const SAVE_DELAY_MS = 250;
let saveTimer: number | null = null;

/** 这次启动能不能自动连：密码类必须已经托管过，私钥类必须有私钥文件 */
function canAutoConnect(meta: SessionMeta): boolean {
  const auth = meta.authType ?? "password";
  if (auth === "agent") return true;
  if (auth === "key") return !!meta.keyPath;
  return !!meta.savePassword;
}

/** 请求某个标签挂载后自动连一次 */
export function requestAutoConnect(tabId: string) {
  if (!store.ui.autoConnect.includes(tabId)) store.ui.autoConnect.push(tabId);
}

/**
 * 取用一次自动连接许可。
 *
 * 取完就删：终端组件重挂载（切页面、改布局）不该再连一次，
 * 否则用户手动断开过的标签会被悄悄重连回来。
 */
export function consumeAutoConnect(tabId: string): boolean {
  const i = store.ui.autoConnect.indexOf(tabId);
  if (i < 0) return false;
  store.ui.autoConnect.splice(i, 1);
  return true;
}

/**
 * 按上次的记录重建标签。会话已被删除的 SSH 标签直接跳过 ——
 * 留一个指向不存在配置的标签只会让人不知道该怎么连。
 */
export function restoreWorkspace() {
  const saved = readWorkspace();
  if (!saved || !saved.tabs.length) return;

  for (const t of saved.tabs) {
    if (t.kind === "local") {
      // 本地终端没有配置可查，照着存下来的 shell 与名字重建；
      // id 沿用以让分屏与「当前标签」还指得回原来那一条
      const shell: LocalShellOption = {
        id: t.shell ?? "",
        label: t.name || "本机",
        wsl: (t.shell ?? "").startsWith("wsl:"),
      };
      createLocalSession(shell, { id: t.id, name: t.name });
      continue;
    }
    const meta = store.sessions.find((s) => s.id === t.id);
    if (!meta) continue;
    openSession(meta);
    // 自动连的判定放在这里而不是组件里：这里拿得到会话配置，
    // 组件只知道「有没有许可」，不需要再懂认证方式
    if (canAutoConnect(meta)) requestAutoConnect(meta.id);
  }

  // 分屏只还原还活着的标签：被删掉的会话不该留下一个空窗格
  for (const [tabId, dir] of Object.entries(saved.splits)) {
    if (store.tabs.some((t) => t.id === tabId)) store.splits[tabId] = dir;
  }

  // openSession 会把视图按到终端页，所以当前页面要在最后设
  store.ui.workView = saved.workView;
  const active = store.tabs.some((t) => t.id === saved.activeTab)
    ? saved.activeTab
    : store.tabs[0]?.id;
  if (active) selectTab(active);
}

/** 当前布局的快照；只有这些字段会进 localStorage */
function snapshot(): WorkspaceState {
  const tabs: WorkspaceTab[] = store.tabs.map((t) => {
    const local = store.localSessions.find((s) => s.id === t.id);
    // 本地会话是内存造的，重启后没人知道它叫什么、用什么 shell，只能一起存
    return local
      ? { id: t.id, kind: "local", shell: local.localShell ?? "", name: t.name }
      : { id: t.id, kind: "ssh" };
  });
  return {
    tabs,
    activeTab: store.activeTab,
    splits: { ...store.splits },
    workView: store.ui.workView,
  };
}

/**
 * 开始把布局变化写回 localStorage。
 *
 * 必须在 `restoreWorkspace()` 之后调用：先挂监听的话，恢复前那一刻的空标签
 * 集合会立刻把上次的记录冲掉。
 */
export function setupWorkspacePersist() {
  watch(
    () => snapshot(),
    (ws) => {
      if (saveTimer !== null) window.clearTimeout(saveTimer);
      saveTimer = window.setTimeout(() => {
        saveTimer = null;
        writeWorkspace(ws);
      }, SAVE_DELAY_MS);
    },
    { deep: true }
  );
}
