/**
 * 文件操作：选中、新建/重命名、删除、下载、右键菜单。
 *
 * 所有错误都落到 `store.sftp.error` 而不是 alert —— 面板里有专门一行显示，
 * 和目录读取失败共用同一个出口。
 */

import { computed, ref } from "vue";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  insertToTerminal,
  listDir,
  makeDir,
  openInEditor,
  openPreview,
  pickAndDownload,
  pickAndUpload,
  pickAndUploadDir,
  removeEntry,
  renameEntry,
  store,
  type RemoteEntry,
} from "../../store";
import { errText } from "../../utils/error";
import { quotePath } from "./fileIcon";

export type EditingState = {
  mode: "mkdir" | "rename";
  value: string;
  base?: RemoteEntry;
};

export type ContextMenuState = { x: number; y: number; entry: RemoteEntry };

export type ContextAction =
  "view" | "edit" | "insert" | "copy" | "download" | "rename" | "perm" | "delete";

export function useFileActions() {
  const selectedEntry = computed<RemoteEntry | null>(() => {
    const p = store.sftp.selected[0];
    if (!p) return null;
    return store.sftp.entries.find((e) => e.path === p) ?? null;
  });

  /** 内联输入：新建文件夹 / 重命名共用一行 */
  const editing = ref<EditingState | null>(null);
  const busy = ref(false);

  const ctx = ref<ContextMenuState | null>(null);

  /** 权限对话框的目标项；null 表示没开 */
  const permTarget = ref<RemoteEntry | null>(null);

  function selectRow(e: RemoteEntry) {
    store.sftp.selected = [e.path];
  }

  function openDir(e: RemoteEntry) {
    if (e.dir) listDir(e.path);
  }

  /** 双击文件与右键「查看内容」共用 */
  async function doView(e: RemoteEntry) {
    if (e.dir) {
      await listDir(e.path);
      return;
    }
    await openPreview(e);
  }

  function startMkdir() {
    editing.value = { mode: "mkdir", value: "" };
  }

  function startRename() {
    const e = selectedEntry.value;
    if (!e) return;
    editing.value = { mode: "rename", value: e.name, base: e };
  }

  function cancelEdit() {
    editing.value = null;
  }

  async function commitEdit() {
    const ed = editing.value;
    if (!ed) return;
    const name = ed.value.trim();
    if (!name) return;
    const dup = store.sftp.entries.some((e) => e.name === name && e.path !== ed.base?.path);
    if (dup) {
      store.sftp.error = `已存在同名项目：${name}`;
      return;
    }
    busy.value = true;
    try {
      if (ed.mode === "mkdir") await makeDir(name);
      else if (ed.base) await renameEntry(ed.base.path, name);
      editing.value = null;
    } catch (e) {
      store.sftp.error = errText(e, "操作失败");
    } finally {
      busy.value = false;
    }
  }

  async function doDelete() {
    const e = selectedEntry.value;
    if (!e) return;
    busy.value = true;
    try {
      await removeEntry(e);
    } catch (err) {
      store.sftp.error = errText(err, "删除失败");
    } finally {
      busy.value = false;
    }
  }

  async function doDownload() {
    const e = selectedEntry.value;
    if (!e) return;
    await pickAndDownload([e]);
  }

  async function doUpload() {
    await pickAndUpload();
  }

  /** 目录只能走系统对话框的目录模式 —— 文件名多选和目录单选不能混在一次调用里 */
  async function doUploadDir() {
    await pickAndUploadDir();
  }

  /** 右键先选中，菜单里的重命名/删除才有的放矢；坐标要夹在视口内 */
  function openCtx(ev: MouseEvent, e: RemoteEntry) {
    ev.preventDefault();
    selectRow(e);
    const w = 196;
    const h = 8 * 28 + 14;
    ctx.value = {
      x: Math.min(ev.clientX, window.innerWidth - w - 8),
      y: Math.min(ev.clientY, window.innerHeight - h - 8),
      entry: e,
    };
  }

  function closeCtx() {
    ctx.value = null;
  }

  async function ctxAction(a: ContextAction) {
    const it = ctx.value;
    ctx.value = null;
    if (!it) return;
    const e = it.entry;
    if (a === "view") {
      await doView(e);
    } else if (a === "edit") {
      await openInEditor(e);
    } else if (a === "insert") {
      insertToTerminal(quotePath(e.path) + " ");
    } else if (a === "copy") {
      try {
        await writeText(e.path);
      } catch {
        store.sftp.error = "写入剪贴板失败";
      }
    } else if (a === "download") {
      await doDownload();
    } else if (a === "rename") {
      startRename();
    } else if (a === "perm") {
      permTarget.value = e;
    } else if (a === "delete") {
      await doDelete();
    }
  }

  return {
    selectedEntry,
    editing,
    busy,
    ctx,
    permTarget,
    selectRow,
    openDir,
    startMkdir,
    startRename,
    cancelEdit,
    commitEdit,
    doDelete,
    doDownload,
    doUpload,
    doUploadDir,
    doView,
    openCtx,
    closeCtx,
    ctxAction,
  };
}
