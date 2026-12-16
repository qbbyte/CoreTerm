<script setup lang="ts">
/**
 * 双栏模式下的「本机」侧：只读浏览 + 选中上传。
 *
 * 不做本地的新建/改名/删除 —— 这个面板的职责是"挑文件传上去"，
 * 本机文件管理交给系统资源管理器，避免把 SFTP 面板做成两个文件管理器。
 */

import { computed, ref, watch } from "vue";
import { ArrowUp, File, Folder, RefreshCw } from "lucide-vue-next";

import { localParentDir, openLocalDir, store } from "../../store";
import { buildLocalCrumbs } from "../../utils/sftp";

const sel = ref<Set<string>>(new Set());

const entries = computed(() => store.sftp.localEntries);
const path = computed(() => store.sftp.localPath);
const crumbs = computed(() => buildLocalCrumbs(path.value));
const count = computed(() => sel.value.size);

function isOn(p: string) {
  return sel.value.has(p);
}

function toggle(e: { path: string; dir: boolean }) {
  const next = new Set(sel.value);
  if (next.has(e.path)) next.delete(e.path);
  else next.add(e.path);
  sel.value = next;
  // 中间那列的上传按钮读的是 store 里的这份，两处不能各存一份
  store.sftp.localSelected = [...next];
}

function open(e: { path: string; dir: boolean }) {
  if (!e.dir) return;
  sel.value = new Set();
  store.sftp.localSelected = [];
  void openLocalDir(e.path);
}

// 中间那列传完之后会清空 store 里的选中，这里跟着取消高亮
watch(
  () => store.sftp.localSelected,
  (v) => {
    const same = v.length === sel.value.size && v.every((p) => sel.value.has(p));
    if (!same) sel.value = new Set(v);
  }
);
function sizeText(n: number) {
  if (!n) return "—";
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}

function up() {
  const p = localParentDir();
  if (p && p !== path.value) void openLocalDir(p);
}
</script>

<template>
  <div class="local">
    <div class="lbar">
      <button class="icon-btn" title="上一级" :disabled="!path" @click="up">
        <ArrowUp :size="13" :stroke-width="1.5" />
      </button>
      <div class="lpath lcrumbs" :title="path">
        <template v-if="crumbs.length">
          <template v-for="(c, i) in crumbs" :key="c.path">
            <span v-if="i > 0" class="lsep">/</span>
            <span v-if="i === crumbs.length - 1" class="lcrumb cur ellipsis">{{ c.label }}</span>
            <button v-else class="lcrumb ellipsis" @click="openLocalDir(c.path)">
              {{ c.label }}
            </button>
          </template>
        </template>
        <span v-else class="lcrumb cur">本机</span>
      </div>
      <button
        class="icon-btn"
        title="刷新"
        :disabled="!path || store.sftp.localLoading"
        @click="openLocalDir(path)"
      >
        <RefreshCw :size="12" :stroke-width="1.5" :class="{ spin: store.sftp.localLoading }" />
      </button>
    </div>

    <p v-if="store.sftp.localError" class="lerr ellipsis" :title="store.sftp.localError">
      {{ store.sftp.localError }}
    </p>

    <div class="llist scroll-y">
      <div
        v-for="e in entries"
        :key="e.path"
        class="lrow"
        :class="{ on: isOn(e.path) }"
        tabindex="0"
        @click="toggle(e)"
        @focus="!isOn(e.path) && toggle(e)"
        @dblclick="open(e)"
        @keydown.enter.self="open(e)"
      >
        <component
          :is="e.dir ? Folder : File"
          :size="13"
          :stroke-width="1.5"
          :class="e.dir ? 'ico-dir' : 'ico-file'"
        />
        <span class="lname ellipsis">{{ e.name }}</span>
        <span class="lsize tabular">{{ e.dir ? "—" : sizeText(e.size) }}</span>
      </div>

      <p v-if="!entries.length && !store.sftp.localLoading" class="lempty">空目录</p>
    </div>

    <div class="lfoot">
      <span class="dim">{{ count ? `已选 ${count} 项` : "双击进入目录，单击选中后可传" }}</span>
    </div>
  </div>
</template>

<style scoped>
.local {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  background: var(--c-bg-surface);
  border-right: 1px solid var(--c-border-subtle);
}

.lbar {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: 0 0 auto;
  height: 32px;
  padding: 0 4px 0 6px;
  border-bottom: 1px solid var(--c-border-subtle);
}
.lpath {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.lcrumbs {
  display: flex;
  align-items: center;
  gap: 1px;
  overflow: hidden;
  white-space: nowrap;
}
.lsep {
  flex: 0 0 auto;
  color: var(--c-text-disabled);
  margin: 0 1px;
}
.lcrumb {
  flex: 0 0 auto;
  max-width: 120px;
  padding: 1px 3px;
  border-radius: 3px;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  line-height: 16px;
}
button.lcrumb:hover {
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
.lcrumb.cur {
  flex: 0 1 auto;
  min-width: 0;
  color: var(--c-text-secondary);
  cursor: default;
}

.icon-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 22px;
  height: 22px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.icon-btn:hover:not(:disabled) {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.icon-btn:disabled {
  color: var(--c-text-disabled);
}
.spin {
  animation: lspin 1s linear infinite;
}
@keyframes lspin {
  to {
    transform: rotate(360deg);
  }
}

.lerr {
  flex: 0 0 auto;
  margin: 0;
  padding: 4px 8px;
  font-size: var(--fs-11);
  color: var(--c-danger);
  background: var(--c-danger-soft);
}

.llist {
  flex: 1 1 auto;
  min-height: 0;
  padding: 2px 0;
}

.lrow {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 26px;
  padding: 0 8px;
  cursor: default;
}
.lrow:hover {
  background: var(--c-bg-hover);
}
.lrow.on {
  background: var(--c-accent-soft);
  color: var(--c-accent);
}
.ico-dir {
  color: var(--c-accent);
  flex: 0 0 auto;
}
.ico-file {
  color: var(--c-text-tertiary);
  flex: 0 0 auto;
}
.lname {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-12);
}
.lsize {
  flex: 0 0 auto;
  font-size: 10px;
  color: var(--c-text-tertiary);
}

.lempty {
  margin: 0;
  padding: 28px 8px;
  text-align: center;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}

.lfoot {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  flex: 0 0 auto;
  height: 30px;
  padding: 0 8px;
  border-top: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.up-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 8px;
  border-radius: var(--r-xs);
  background: var(--c-accent);
  color: #fff;
  font-size: var(--fs-11);
}
.up-btn:disabled {
  background: var(--c-bg-sunken);
  color: var(--c-text-disabled);
}
</style>
