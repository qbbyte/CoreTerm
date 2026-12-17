<script setup lang="ts">
/**
 * 工作集：把「这几台一起看」存成一条，点一下把标签一次摆出来。
 *
 * 建的方式只有两种，都是已经站在眼前的东西：
 * - 从当前打开的标签建（把现在这一屏存下来）；
 * - 从主机库的某个分组建（巡检一个组时不用一台台点）。
 *
 * 成员是会话 id，缺的那几台打开时跳过并说明 —— 删了会话之后这里不自动清理，
 * 因为「删了两天又导回来」很常见，静默丢成员反而会让人以为保存失败了。
 */

import { computed, ref, watch } from "vue";
import { Layers, Play, Trash2 } from "lucide-vue-next";

import ModalDialog from "./common/ModalDialog.vue";
import {
  createWorksetFromGroup,
  createWorksetFromTabs,
  openWorkset,
  removeWorkset,
  store,
  worksets,
} from "../store";
import { allGroupPaths } from "../utils/groups";

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();

const tabName = ref("");
const groupPath = ref("");
const note = ref("");
const confirming = ref("");

/** 有个组可挑才显示「从分组建」那一行 */
const groups = computed(() => allGroupPaths(store.sessions));

const tabCount = computed(() => new Set(store.tabs.map((t) => t.id)).size);

/** 一条工作集里还活着的会话数：用来给「3 台已不在主机库」这种提示做底 */
function aliveCount(ids: string[]) {
  const alive = new Set(store.sessions.map((s) => s.id));
  return ids.filter((id) => alive.has(id)).length;
}

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    tabName.value = "";
    groupPath.value = groups.value[0] ?? "";
    note.value = "";
    confirming.value = "";
  }
);

function fromTabs() {
  const ws = createWorksetFromTabs(tabName.value.trim() || undefined);
  note.value = ws ? `已存为「${ws.name}」，共 ${ws.sessionIds.length} 台` : "当前没有可存的标签";
  tabName.value = "";
}

function fromGroup() {
  if (!groupPath.value) return;
  const ws = createWorksetFromGroup(groupPath.value, tabName.value.trim() || undefined);
  note.value = ws ? `已存为「${ws.name}」，共 ${ws.sessionIds.length} 台` : "这个分组下没有主机";
  tabName.value = "";
}

/** 打开一条：`open` 这个名字留给 ModalDialog 的 prop，不能重名 */
function openThis(id: string) {
  const r = openWorkset(id);
  if (!r.opened) {
    note.value = "这条工作集里的会话都不在主机库了";
    return;
  }
  note.value = r.missing.length
    ? `已开 ${r.opened} 个标签，另有 ${r.missing.length} 台的会话已不在主机库`
    : `已开 ${r.opened} 个标签`;
  emit("close");
}

function drop(id: string) {
  if (confirming.value !== id) {
    confirming.value = id;
    return;
  }
  removeWorkset(id);
  confirming.value = "";
}
</script>

<template>
  <ModalDialog :open="open" width="440px" :z-index="110" aria-label="工作集" @close="emit('close')">
    <header class="ws-head">
      <Layers :size="15" :stroke-width="1.5" class="ws-ico" />
      <span class="ws-title">工作集</span>
      <span class="ws-sub">把常一起看的几台存成一条，点一下摆出标签</span>
    </header>

    <div class="ws-body">
      <!-- 新建：两种来源，名字可选（留空按来源自动起名） -->
      <div class="ws-new">
        <input
          v-model="tabName"
          class="ws-name"
          placeholder="名称（可留空）"
          spellcheck="false"
          @keydown.enter="fromTabs()"
        />
        <button class="btn-line" :disabled="!tabCount" @click="fromTabs()">
          从当前标签存（{{ tabCount }}）
        </button>
      </div>
      <div v-if="groups.length" class="ws-new">
        <select v-model="groupPath" class="ws-name" aria-label="选择分组">
          <option v-for="g in groups" :key="g" :value="g">{{ g }}</option>
        </select>
        <button class="btn-line" @click="fromGroup()">从该分组建</button>
      </div>

      <p v-if="note" class="ws-note">{{ note }}</p>

      <p v-if="!worksets.length" class="ws-hint">
        还没有工作集。开好几个标签后点「从当前标签存」，下次一条就能把它们全摆回来。
      </p>
      <div v-else class="ws-list">
        <div v-for="w in worksets" :key="w.id" class="ws-row">
          <div class="ws-row-main">
            <span class="ws-row-name ellipsis">{{ w.name }}</span>
            <span class="ws-row-n tabular">
              {{ aliveCount(w.sessionIds) }}/{{ w.sessionIds.length }} 台
            </span>
          </div>
          <button class="ws-act" title="打开这组标签" @click="openThis(w.id)">
            <Play :size="12" :stroke-width="1.6" />
            打开
          </button>
          <button
            class="ws-act"
            :class="{ danger: confirming === w.id }"
            :title="confirming === w.id ? '再点一次删除' : '删除这条工作集（不影响会话）'"
            @click="drop(w.id)"
          >
            <Trash2 :size="12" :stroke-width="1.6" />
            {{ confirming === w.id ? "确认" : "删除" }}
          </button>
        </div>
      </div>
    </div>

    <footer class="ws-foot">
      <span class="ws-foot-note">工作集只存在本机，不随会话包导出</span>
      <button class="btn-ghost" @click="emit('close')">关闭</button>
    </footer>
  </ModalDialog>
</template>

<style scoped>
/* 外壳（遮罩、卡片、Esc、焦点圈定）走 components/common/ModalDialog.vue */
.ws-head {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: 44px;
  padding: 0 var(--pad-dialog-x);
  border-bottom: 1px solid var(--c-border-subtle);
}
.ws-ico {
  color: var(--c-accent);
}
.ws-title {
  font-size: var(--fs-14);
  font-weight: 600;
}
.ws-sub {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ws-body {
  max-height: 360px;
  overflow-y: auto;
  padding: var(--s-2) var(--pad-dialog-x);
}

.ws-new {
  display: flex;
  gap: var(--s-2);
  padding: 3px 0;
}
.ws-name {
  flex: 1 1 auto;
  min-width: 0;
  height: 26px;
  padding: 0 var(--s-2);
  font: inherit;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
  background: var(--c-bg-base);
  border: 1px solid var(--c-border-strong);
  border-radius: var(--r-xs);
  outline: none;
}
.ws-name:focus {
  border-color: var(--c-accent);
  box-shadow: 0 0 0 2px var(--c-accent-soft);
}

.ws-note {
  margin: 4px 0;
  padding: 5px 8px;
  border-radius: var(--r-sm);
  background: var(--c-accent-soft);
  color: var(--c-accent);
  font-size: var(--fs-11);
  line-height: 1.5;
}
.ws-hint {
  margin: 6px 0;
  font-size: var(--fs-11);
  line-height: 1.6;
  color: var(--c-text-tertiary);
}

.ws-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin-top: 4px;
}
.ws-row {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: 30px;
  padding: 0 4px 0 8px;
  border-radius: var(--r-sm);
}
.ws-row:hover {
  background: var(--c-bg-hover);
}
.ws-row-main {
  display: flex;
  flex: 1 1 auto;
  align-items: baseline;
  gap: var(--s-2);
  min-width: 0;
}
.ws-row-name {
  min-width: 0;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.ws-row-n {
  flex: 0 0 auto;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.ws-act {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 3px;
  height: 22px;
  padding: 0 7px;
  font: inherit;
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
  background: transparent;
  border: 1px solid transparent;
  border-radius: var(--r-xs);
  cursor: pointer;
}
.ws-act:hover {
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
.ws-act.danger {
  color: var(--c-danger);
  background: var(--c-danger-soft);
}

.ws-foot {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  padding: var(--s-2) var(--pad-dialog-x) var(--s-3);
  border-top: 1px solid var(--c-border-subtle);
}
.ws-foot-note {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
