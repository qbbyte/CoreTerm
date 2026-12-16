<script setup lang="ts">
/**
 * 远端目录列表：可排序的列头 + 筛选结果行 + 加载/空/错误提示。
 * 选中态直接读 `store.sftp.selected`，所以右键菜单与工具栏天然同步。
 *
 * 行走虚拟滚动：远端目录动辄几千个文件，全量 `v-for` 会在切目录时卡住主线程。
 * 只有可视区（上下各多 8 行）真正进 DOM，滚动时只改窗口的 translateY。
 *
 * 拖拽移动：行可以拖到同目录的文件夹行上，移动结果由 `moveRemoteEntry` 落到后端。
 */

import { ArrowDown, ArrowUp, ChevronsUpDown, LoaderCircle } from "lucide-vue-next";
import { computed, ref, watch } from "vue";

import { useVirtualList } from "../../composables/useVirtualList";
import {
  fmtSize,
  fmtTime,
  listDir,
  moveRemoteEntry,
  openPreview,
  store,
  toggleSftpSort,
  type RemoteEntry,
} from "../../store";
import { errText } from "../../utils/error";
import { canMoveEntry, filterAndSortEntries, type SftpSortKey } from "../../utils/sftp";
import { iconOf } from "./fileIcon";

const emit = defineEmits<{
  contextmenu: [event: MouseEvent, entry: RemoteEntry];
}>();

/** 行高以 tokens.css 的 --h-row-file 为准，读不到才用兜底值，避免 JS/CSS 各说各话导致错位 */
function cssPx(name: string, fallback: number) {
  const raw = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const n = Number.parseFloat(raw);
  return Number.isFinite(n) && n > 0 ? n : fallback;
}
const ROW_H = cssPx("--h-row-file", 26);

const entries = computed(() =>
  filterAndSortEntries(store.sftp.entries, {
    query: store.sftp.filter,
    sortKey: store.sftp.sortKey,
    sortDir: store.sftp.sortDir,
  })
);
const { el, slice, offsetY, bodyH, onScroll, resetScroll } = useVirtualList<RemoteEntry>(
  entries,
  ROW_H,
  8
);

// 进新目录、改筛选词或换排序方式都回到顶部；同一目录刷新（上传完重列）保持原位
watch(
  () => [store.sftp.remotePath, store.sftp.filter, store.sftp.sortKey, store.sftp.sortDir],
  () => resetScroll()
);

// 当前选中项被筛选隐藏时清掉选中，避免工具栏对着一个看不见的文件操作
watch(entries, (list) => {
  const sel = store.sftp.selected[0];
  if (sel && !list.some((e) => e.path === sel)) store.sftp.selected = [];
});

function sortIcon(key: SftpSortKey) {
  if (store.sftp.sortKey !== key) return ChevronsUpDown;
  return store.sftp.sortDir === "asc" ? ArrowUp : ArrowDown;
}

function sortHint(key: SftpSortKey, label: string): string {
  if (store.sftp.sortKey !== key) return `按${label}排序`;
  return store.sftp.sortDir === "asc" ? `${label}升序，点击改为降序` : `${label}降序，点击改为升序`;
}

function selectRow(e: RemoteEntry) {
  store.sftp.selected = [e.path];
}

/** 双击：目录进下一层，文件直接看内容 */
function openEntry(e: RemoteEntry) {
  if (e.dir) listDir(e.path);
  else void openPreview(e);
}

/* ---------------- 拖拽移动（行 → 目录行） ---------------- */
const dropPath = ref<string | null>(null);

function onDragStart(ev: DragEvent, e: RemoteEntry) {
  store.sftp.dragEntry = e;
  if (ev.dataTransfer) {
    ev.dataTransfer.effectAllowed = "move";
    // WebView2 必须写一条数据 dragstart 才成立
    ev.dataTransfer.setData("text/plain", e.path);
  }
}

function onDragEnd() {
  store.sftp.dragEntry = null;
  dropPath.value = null;
}

function acceptsDrop(e: RemoteEntry): boolean {
  const drag = store.sftp.dragEntry;
  return !!drag && e.dir && canMoveEntry(drag, e.path);
}

function onRowDragOver(ev: DragEvent, e: RemoteEntry) {
  if (!acceptsDrop(e)) return;
  ev.preventDefault();
  if (ev.dataTransfer) ev.dataTransfer.dropEffect = "move";
  dropPath.value = e.path;
}

function onRowDragLeave(ev: DragEvent, e: RemoteEntry) {
  // 移入子元素也会触发 dragleave：真正离开当前行才取消高亮
  const next = ev.relatedTarget as Node | null;
  if (next && (ev.currentTarget as HTMLElement | null)?.contains(next)) return;
  if (dropPath.value === e.path) dropPath.value = null;
}

async function onDrop(ev: DragEvent, e: RemoteEntry) {
  if (!acceptsDrop(e)) return;
  ev.preventDefault();
  const drag = store.sftp.dragEntry;
  dropPath.value = null;
  if (!drag) return;
  try {
    await moveRemoteEntry(drag, e.path);
  } catch (err) {
    store.sftp.error = errText(err, "移动失败");
  } finally {
    store.sftp.dragEntry = null;
  }
}
</script>

<template>
  <div class="col-head">
    <button
      class="col-sort c-name"
      :class="{ on: store.sftp.sortKey === 'name' }"
      :title="sortHint('name', '名称')"
      @click="toggleSftpSort('name')"
    >
      <span>名称</span>
      <component :is="sortIcon('name')" :size="11" :stroke-width="1.5" />
    </button>
    <button
      class="col-sort c-size"
      :class="{ on: store.sftp.sortKey === 'size' }"
      :title="sortHint('size', '大小')"
      @click="toggleSftpSort('size')"
    >
      <span>大小</span>
      <component :is="sortIcon('size')" :size="11" :stroke-width="1.5" />
    </button>
    <button
      class="col-sort c-mtime"
      :class="{ on: store.sftp.sortKey === 'mtime' }"
      :title="sortHint('mtime', '修改时间')"
      @click="toggleSftpSort('mtime')"
    >
      <span>修改时间</span>
      <component :is="sortIcon('mtime')" :size="11" :stroke-width="1.5" />
    </button>
  </div>

  <div ref="el" class="scroll-y rows" @scroll.passive="onScroll">
    <div class="v-body" :style="{ height: `${bodyH}px` }">
      <div class="v-win" :style="{ transform: `translateY(${offsetY}px)` }">
        <div
          v-for="e in slice"
          :key="e.path"
          class="row-file"
          :class="{
            'row-on': store.sftp.selected[0] === e.path,
            'row-dragging': store.sftp.dragEntry?.path === e.path,
            'row-drop': dropPath === e.path,
          }"
          draggable="true"
          tabindex="0"
          @click="selectRow(e)"
          @focus="selectRow(e)"
          @dblclick="openEntry(e)"
          @keydown.enter.self="openEntry(e)"
          @contextmenu="emit('contextmenu', $event, e)"
          @dragstart="onDragStart($event, e)"
          @dragend="onDragEnd"
          @dragover="onRowDragOver($event, e)"
          @dragleave="onRowDragLeave($event, e)"
          @drop="onDrop($event, e)"
        >
          <span class="c-name namecell">
            <component
              :is="iconOf(e).icon"
              :size="14"
              :stroke-width="1.5"
              class="ficon"
              :style="{ color: iconOf(e).color }"
            />
            <span class="ellipsis">{{ e.name }}</span>
          </span>
          <span class="c-size tabular dim">{{ e.dir ? "—" : fmtSize(e.size) }}</span>
          <span class="c-mtime tabular dim">{{ fmtTime(e.mtime) }}</span>
        </div>
      </div>
    </div>

    <div v-if="store.sftp.loading" class="hint">
      <LoaderCircle :size="13" :stroke-width="1.5" class="spin" />
      <span>读取中…</span>
    </div>
    <div v-else-if="!store.sftp.entries.length" class="hint">空目录</div>
    <div v-else-if="!entries.length" class="hint">
      <span class="ellipsis">没有匹配“{{ store.sftp.filter.trim() }}”的项目</span>
    </div>

    <div v-if="store.sftp.error" class="err-row">
      <span class="ellipsis">{{ store.sftp.error }}</span>
      <button class="mini-btn" @click="store.sftp.error = ''">知道了</button>
    </div>
  </div>
</template>
