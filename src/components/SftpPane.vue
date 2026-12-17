<script setup lang="ts">
/**
 * SFTP 面板：工具栏 + 路径条 + 目录列表 + 五类弹层（右键菜单 / 拖拽确认 / 覆盖确认 / 文本预览 / 端口转发）。
 *
 * 只做装配与状态汇总，具体逻辑在 sftp/ 下：
 *   usePathBar.ts     面包屑与路径直达
 *   useDragUpload.ts  系统拖拽上传
 *   useFileActions.ts 选中、新建、重命名、删除、右键菜单
 *   *                 Sftp*.vue 为展示层子组件
 * 样式统一在 sftp/sftp.css，选择器带 `.sftp` / `.cf` / `.ctx` 前缀。
 */

import { computed, ref } from "vue";
import { ExternalLink, Search, X } from "lucide-vue-next";
import { ArrowDownToLine, ArrowUpFromLine, CloudUpload } from "lucide-vue-next";
import {
  downloadToLocalDir,
  refreshDir,
  resolveUploadChoices,
  stopEditWatch,
  store,
  toggleDual,
  uploadLocalPaths,
} from "../store";
import { countMatched } from "../utils/sftp";
import LocalFileList from "./sftp/LocalFileList.vue";
import SftpConflictDialog from "./sftp/SftpConflictDialog.vue";
import SftpContextMenu from "./sftp/SftpContextMenu.vue";
import SftpDropConfirm from "./sftp/SftpDropConfirm.vue";
import SftpDropHot from "./sftp/SftpDropHot.vue";
import SftpEditRow from "./sftp/SftpEditRow.vue";
import SftpEmptyState from "./sftp/SftpEmptyState.vue";
import SftpFileList from "./sftp/SftpFileList.vue";
import SftpPathBar from "./sftp/SftpPathBar.vue";
import SftpPermDialog from "./sftp/SftpPermDialog.vue";
import SftpPreviewDialog from "./sftp/SftpPreviewDialog.vue";
import SftpToolbar from "./sftp/SftpToolbar.vue";
import { useDragUpload } from "./sftp/useDragUpload";
import { useFileActions, type EditingState } from "./sftp/useFileActions";

/**
 * compact：塞在左列下半区（约 220–300px 宽、高度也只有两三百）时用。
 * 双栏在这么窄的地方两边都只剩半列文件名的宽度，等于谁都看不清，所以直接禁掉；
 * 面板自带的「拖动文件到此处上传」大块提示也不给了，把高度全留给列表。
 */
const props = withDefaults(defineProps<{ compact?: boolean }>(), { compact: false });
const dual = computed(() => !props.compact && store.sftp.dual);

const rootRef = ref<HTMLElement>();
const connected = computed(() => store.conn.status === "online");
const ready = computed(() => store.sftp.status === "ready");
/** 当前筛选命中的项目数：显示在筛选栏右侧，空筛选时就是总数 */
const matched = computed(() => countMatched(store.sftp.entries, store.sftp.filter));

/** 转发已经是工具面板的一页，这里只负责把面板切过去，不再另开模态 */
function openForwardTab() {
  store.ui.toolTab = "forward";
  store.ui.toolOpen = true;
}

/** 中间列：本机 → 远端（复用上传那条链路，同名冲突照旧弹确认） */
async function dualUpload() {
  const paths = [...store.sftp.localSelected];
  if (!paths.length) return;
  await uploadLocalPaths(paths);
  store.sftp.localSelected = [];
}

/** 中间列：远端 → 本机当前目录（不再弹目录选择，目标就是左列所在目录） */
async function dualDownload() {
  const paths = [...store.sftp.selected];
  if (!paths.length || !store.sftp.localPath) return;
  await downloadToLocalDir(paths, store.sftp.localPath);
}

const { dropHot, pendingDrop, confirmDrop, cancelDrop } = useDragUpload(rootRef);

const {
  selectedEntry,
  editing,
  busy,
  ctx,
  permTarget,
  startMkdir,
  startRename,
  cancelEdit,
  commitEdit,
  doDelete,
  doDownload,
  doUpload,
  doUploadDir,
  openCtx,
  closeCtx,
  ctxAction,
} = useFileActions();

/** v-if 收窄到模板里不一定生效，给输入行一个恒非空的模型 */
const editingValue = computed<EditingState>(() => editing.value ?? { mode: "mkdir", value: "" });

/** 外部编辑器状态条：文件名 + 当前同步状态 */
const editName = computed(() => {
  const p = store.sftp.editing?.remotePath ?? "";
  return p.split("/").filter(Boolean).pop() ?? p;
});
const editState = computed(() => {
  const s = store.sftp.editing;
  if (!s) return "";
  if (s.state === "saving") return "回传中…";
  if (s.state === "error") return "回传失败";
  if (s.state === "saved") return "已回传";
  return "编辑中";
});
</script>

<template>
  <aside ref="rootRef" class="panel sftp" :class="{ 'is-dual': dual, 'is-compact': compact }">
    <LocalFileList v-if="dual" class="local-side" />
    <!-- 双栏中间一列：把「选中 → 传到对面」做成两个明确的方向按钮 -->
    <div v-if="dual" class="dual-mid">
      <button
        class="dual-btn"
        title="把选中的本机文件上传到当前远端目录"
        :disabled="!store.sftp.localSelected.length || !ready"
        @click="dualUpload"
      >
        <ArrowUpFromLine :size="13" :stroke-width="1.5" />
      </button>
      <button
        class="dual-btn"
        title="把选中的远端文件下载到本机当前目录"
        :disabled="!selectedEntry || !store.sftp.localPath"
        @click="dualDownload"
      >
        <ArrowDownToLine :size="13" :stroke-width="1.5" />
      </button>
    </div>
    <div class="remote-side">
      <SftpToolbar
        :ready="ready"
        :connected="connected"
        :has-selection="!!selectedEntry"
        :dual="dual"
        :compact="compact"
        @upload="doUpload"
        @upload-dir="doUploadDir"
        @download="doDownload"
        @mkdir="startMkdir"
        @rename="startRename"
        @remove="doDelete"
        @refresh="refreshDir"
        @tunnel="openForwardTab"
        @dual="toggleDual"
      />

      <template v-if="ready">
        <SftpPathBar />

        <!-- 当前目录筛选：只影响显示，不改变远端内容；切目录自动清空 -->
        <div class="sftp-filter">
          <Search :size="12" :stroke-width="1.5" class="filter-ico" />
          <input
            v-model="store.sftp.filter"
            class="filter-input"
            placeholder="筛选当前目录…"
            spellcheck="false"
            aria-label="筛选当前目录"
            @keydown.esc.prevent="store.sftp.filter = ''"
          />
          <span v-if="store.sftp.filter" class="filter-count tabular"
            >{{ matched }} / {{ store.sftp.entries.length }}</span
          >
          <button
            v-if="store.sftp.filter"
            class="filter-clear"
            title="清空筛选"
            aria-label="清空筛选"
            @click="store.sftp.filter = ''"
          >
            <X :size="11" :stroke-width="1.5" />
          </button>
        </div>

        <!-- 用本机编辑器打开中的文件：保存即回传，这里给个看得见的状态 -->
        <div v-if="store.sftp.editing" class="sftp-edit-chip">
          <ExternalLink :size="11" :stroke-width="1.5" />
          <span class="ellipsis">{{ editName }}</span>
          <span class="dim">{{ editState }}</span>
          <span class="grow"></span>
          <button class="link" title="停止跟踪这个文件" @click="stopEditWatch">结束</button>
        </div>

        <SftpEditRow
          v-if="editing"
          :model-value="editingValue"
          :busy="busy"
          @update:model-value="editing = $event"
          @submit="commitEdit"
          @cancel="cancelEdit"
        />

        <SftpFileList @contextmenu="openCtx" />

        <!-- 整块面板都能接收拖拽，这里只是把"可以拖"这件事说出来；窄列里省掉这一行 -->
        <div v-if="!compact" class="sftp-dropzone">
          <CloudUpload :size="14" :stroke-width="1.5" />
          拖动文件到此处上传
        </div>

        <div class="sftp-foot">
          <span v-if="store.sftp.filter" class="dim"
            >筛选命中 {{ matched }} / {{ store.sftp.entries.length }} 项</span
          >
          <span v-else class="dim">{{ store.sftp.entries.length }} 项</span>
          <span class="grow"></span>
          <span v-if="!compact" class="dim move-hint">可拖动文件到文件夹上移动</span>
        </div>
      </template>

      <SftpEmptyState
        v-else
        :status="store.sftp.status"
        :connected="connected"
        :error="store.sftp.error"
      />
    </div>

    <SftpContextMenu
      v-if="ctx"
      :menu="ctx"
      :connected="connected"
      :ready="ready"
      @action="ctxAction"
      @close="closeCtx"
    />

    <!-- 拖拽悬停提示：只在真正落在面板上时出现 -->
    <SftpDropHot v-if="dropHot" />

    <!-- 拖拽落点确认：目标目录在松手时定格，确认后才真正写远端 -->
    <SftpDropConfirm
      v-if="pendingDrop"
      :pending="pendingDrop"
      @confirm="confirmDrop"
      @cancel="cancelDrop"
    />

    <!-- 同名覆盖确认：覆盖会丢原文件，必须显式点头 -->
    <SftpConflictDialog @resolve="resolveUploadChoices" @close="store.sftp.pendingUpload = null" />

    <!-- 权限 / 属主：右键「权限与属主」打开 -->
    <SftpPermDialog
      :open="!!permTarget"
      :path="permTarget?.path ?? ''"
      :name="permTarget?.name ?? ''"
      @close="permTarget = null"
    />

    <!-- 文本预览：双击文件或右键「查看内容」打开，只读 -->
    <SftpPreviewDialog v-if="store.sftp.preview || store.sftp.previewLoading" />
  </aside>
</template>
