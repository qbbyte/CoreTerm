<script setup lang="ts">
/**
 * 快捷命令面板：上半是「我存下来的」，下半是「我刚敲过的」。
 *
 * 两个页签共用同一个搜索框与同一套插入动作：
 * 点一下就插到提示符后面，**不自动回车** —— 插进去还能改参数，也不会误执行危险命令。
 *
 * 快捷命令存在 localStorage；命令历史只记本机按键拼出来的整行，不含远端输出，
 * 行首加空格的命令不记（与 shell 的 HISTCONTROL=ignorespace 同习惯）。
 */
import { computed, onBeforeUnmount, onMounted, reactive, ref } from "vue";
import { Check, Clock, Eraser, Pencil, Plus, Search, Trash2, X, Zap } from "lucide-vue-next";
import type { Snippet } from "../../types";
import {
  clearHistory,
  insertToTerminal,
  removeHistory,
  removeSnippet,
  saveSnippet,
  store,
  useSnippet,
} from "../../store";
import { useFocusTrap } from "../../composables/useFocusTrap";
import { isImeEnter } from "../../utils/keyboard";

/** 正在编辑的条目；`id` 为空表示新增 */
const draft = reactive({ id: "", name: "", command: "" });
const editing = ref(false);
const q = ref("");
/** 面板只在打开时挂载，圈定始终生效；关闭后焦点回到终端 */
const snEl = ref<HTMLElement | null>(null);
useFocusTrap(snEl, () => true);

const tab = computed(() => store.ui.snippetTab);

const list = computed(() => {
  const kw = q.value.trim().toLowerCase();
  if (!kw) return store.ui.snippets;
  return store.ui.snippets.filter(
    (s) => s.name.toLowerCase().includes(kw) || s.command.toLowerCase().includes(kw)
  );
});

const recent = computed(() => {
  const kw = q.value.trim().toLowerCase();
  const rows = store.ui.cmdHistory;
  return kw ? rows.filter((c) => c.toLowerCase().includes(kw)) : rows;
});

function close() {
  store.ui.snippetsOpen = false;
  editing.value = false;
}

function startNew() {
  draft.id = "";
  draft.name = "";
  draft.command = "";
  editing.value = true;
  store.ui.snippetTab = "saved";
}

function startEdit(s: Snippet) {
  draft.id = s.id;
  draft.name = s.name;
  draft.command = s.command;
  editing.value = true;
}

// 快捷命令名常用中文：组词中的回车只选词，不保存
function onNameEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  submit();
}

function submit() {
  const command = draft.command.trim();
  if (!command) return;  saveSnippet({
    id: draft.id || crypto.randomUUID(),
    name: draft.name.trim() || command.split(/\s+/)[0] || "命令",
    command,
  });
  editing.value = false;
}

function del(s: Snippet) {
  removeSnippet(s.id);
  if (draft.id === s.id) editing.value = false;
}

/** 历史条目：直接插到提示符后面，不执行 */
function useHistory(cmd: string) {
  insertToTerminal(cmd);
  store.ui.snippetsOpen = false;
}

function onKey(e: KeyboardEvent) {
  if (e.key !== "Escape") return;
  e.stopPropagation();
  if (editing.value) editing.value = false;
  else close();
}

onMounted(() => window.addEventListener("keydown", onKey, true));
onBeforeUnmount(() => window.removeEventListener("keydown", onKey, true));
</script>

<template>
  <Teleport to="body">
    <div class="sn-mask" @click.self="close" @contextmenu.prevent>
      <div ref="snEl" class="sn" role="dialog" aria-modal="true">
        <header class="sn-head">
          <Zap :size="14" :stroke-width="1.5" />
          <span class="sn-title">快捷命令</span>
          <span class="grow"></span>
          <button class="sn-x" title="新增" @click="startNew">
            <Plus :size="14" :stroke-width="1.5" />
          </button>
          <button class="sn-x" title="关闭（Esc）" @click="close">
            <X :size="14" :stroke-width="1.5" />
          </button>
        </header>

        <div class="sn-tools">
          <div class="sn-seg">
            <button :class="{ on: tab === 'saved' }" @click="tab = 'saved'">
              快捷命令
              <span v-if="store.ui.snippets.length" class="sn-n">{{ store.ui.snippets.length }}</span>
            </button>
            <button :class="{ on: tab === 'recent' }" @click="tab = 'recent'">
              最近
              <span v-if="store.ui.cmdHistory.length" class="sn-n">{{
                store.ui.cmdHistory.length
              }}</span>
            </button>
          </div>
          <label class="sn-search">
            <Search :size="12" :stroke-width="1.5" />
            <input
              v-model="q"
              placeholder="搜索命令…"
              spellcheck="false"
              @keydown.stop
            />
          </label>
        </div>

        <div class="sn-body">
          <!-- 快捷命令 -->
          <template v-if="tab === 'saved'">
            <p v-if="!list.length && !editing" class="sn-empty">
              <template v-if="q">没有匹配的快捷命令。</template>
              <template v-else>
                还没有快捷命令。把常敲的那几条（看日志、重启服务、`docker ps`）存进来，以后点一下就填好。
              </template>
            </p>

            <ul v-if="list.length" class="sn-list">
              <li v-for="s in list" :key="s.id">
                <button class="sn-item" :title="`插入：${s.command}`" @click="useSnippet(s)">
                  <span class="sn-name ellipsis">{{ s.name }}</span>
                  <code class="sn-cmd mono ellipsis">{{ s.command }}</code>
                </button>
                <button class="sn-act" title="编辑" @click="startEdit(s)">
                  <Pencil :size="12" :stroke-width="1.5" />
                </button>
                <button class="sn-act danger" title="删除" @click="del(s)">
                  <Trash2 :size="12" :stroke-width="1.5" />
                </button>
              </li>
            </ul>

            <div v-if="editing" class="sn-form">
              <input
                v-model="draft.name"
                class="sn-input"
                placeholder="名称（例如：看 nginx 日志）"
                spellcheck="false"
                @keydown.enter="onNameEnter"
              />
              <textarea
                v-model="draft.command"
                class="sn-input sn-area mono"
                rows="3"
                placeholder="tail -f /var/log/nginx/error.log"
                spellcheck="false"
              ></textarea>
              <div class="sn-form-actions">
                <button class="sn-btn" @click="editing = false">取消</button>
                <button class="sn-btn primary" :disabled="!draft.command.trim()" @click="submit">
                  <Check :size="12" :stroke-width="1.5" />
                  保存
                </button>
              </div>
            </div>
          </template>

          <!-- 最近敲过的 -->
          <template v-else>
            <p v-if="!recent.length" class="sn-empty">
              <template v-if="q">没有匹配的历史命令。</template>
              <template v-else>
                还没有记录。连上终端敲几条命令就会出现在这里；行首加空格的那行不会被记下。
              </template>
            </p>

            <ul v-if="recent.length" class="sn-list">
              <li v-for="c in recent" :key="c">
                <button class="sn-item" :title="`插入：${c}`" @click="useHistory(c)">
                  <code class="sn-cmd mono ellipsis sn-cmd-top">{{ c }}</code>
                </button>
                <button class="sn-act danger" title="从历史里删掉这条" @click="removeHistory(c)">
                  <X :size="12" :stroke-width="1.5" />
                </button>
              </li>
            </ul>

            <div v-if="store.ui.cmdHistory.length" class="sn-form-actions sn-history-foot">
              <span class="sn-hint">
                <Clock :size="11" :stroke-width="1.5" />
                只记最近 200 条
              </span>
              <button class="sn-btn" @click="clearHistory()">
                <Eraser :size="12" :stroke-width="1.5" />
                清空历史
              </button>
            </div>
          </template>
        </div>

        <footer class="sn-foot">点条目插入到提示符后面，不自动执行</footer>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.sn-mask {
  position: fixed;
  inset: 0;
  z-index: 118;
  background: var(--c-press);
}
.sn {
  position: absolute;
  top: 64px;
  right: 16px;
  width: 360px;
  max-height: calc(100vh - 96px);
  display: flex;
  flex-direction: column;
  background: var(--glass-bg-elevated);
  -webkit-backdrop-filter: var(--glass-blur-strong);
  backdrop-filter: var(--glass-blur-strong);
  border-radius: var(--r-lg);
  box-shadow: var(--rim-inset), 0 0 0 1px var(--glass-border),
    var(--shadow-float);
  overflow: hidden;
}
.sn-head {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 40px;
  padding: 0 10px 0 14px;
  border-bottom: 1px solid var(--c-border-subtle);
  color: var(--c-text-secondary);
}
.sn-title {
  font-size: var(--fs-13);
  font-weight: 600;
  color: var(--c-text-primary);
}
.sn-x {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
}
.sn-x:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

/* 页签 + 搜索：都压在标题下面一行，列表尽量多留高度 */
.sn-tools {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 12px 0;
}
.sn-seg {
  display: flex;
  gap: 2px;
  flex: 0 0 auto;
  padding: 2px;
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
  border: 1px solid var(--c-border-subtle);
}
.sn-seg button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 8px;
  border-radius: var(--r-xs);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  white-space: nowrap;
}
.sn-seg button.on {
  background: var(--c-bg-surface);
  color: var(--c-accent);
  box-shadow: var(--shadow-card);
}
.sn-n {
  font-size: 10px;
  opacity: 0.7;
  font-variant-numeric: tabular-nums;
}

.sn-search {
  display: flex;
  align-items: center;
  gap: 5px;
  flex: 1 1 auto;
  min-width: 0;
  height: 26px;
  padding: 0 7px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
  color: var(--c-text-tertiary);
}
.sn-search:focus-within {
  border-color: var(--c-accent);
  background: var(--c-bg-surface);
}
.sn-search input {
  flex: 1 1 auto;
  min-width: 0;
  border: 0;
  outline: none;
  background: transparent;
  font-size: var(--fs-11);
  color: var(--c-text-primary);
}
.sn-search input::placeholder {
  color: var(--c-text-tertiary);
}

.sn-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  overflow-y: auto;
}
.sn-empty {
  margin: 0;
  font-size: var(--fs-12);
  line-height: 1.7;
  color: var(--c-text-tertiary);
}

.sn-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.sn-list li {
  display: flex;
  align-items: center;
  gap: 2px;
}
.sn-item {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px 8px;
  border-radius: var(--r-sm);
  text-align: left;
  border: 1px solid transparent;
}
.sn-item:hover {
  background: var(--c-bg-subtle);
  border-color: var(--c-border-subtle);
}
.sn-name {
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.sn-cmd {
  font-size: 11px;
  color: var(--c-text-tertiary);
}
/* 历史条目只有命令本身，给它正文颜色，扫一眼就能找到 */
.sn-cmd-top {
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.sn-act {
  flex: 0 0 auto;
  width: 22px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.sn-act:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.sn-act.danger:hover {
  color: var(--c-danger);
}

.sn-form {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 8px;
  border-top: 1px dashed var(--c-border-subtle);
}
.sn-input {
  width: 100%;
  padding: 6px 8px;
  border: 1px solid var(--c-border-strong);
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
  font-size: var(--fs-12);
  outline: none;
}
.sn-input:focus {
  border-color: var(--c-accent);
  background: var(--c-bg-surface);
}
.sn-area {
  resize: vertical;
  line-height: 1.5;
}
.sn-form-actions {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}
.sn-history-foot {
  align-items: center;
  justify-content: space-between;
  padding-top: 6px;
  border-top: 1px dashed var(--c-border-subtle);
}
.sn-hint {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  color: var(--c-text-tertiary);
}
.sn-btn {
  height: 26px;
  padding: 0 10px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border-radius: var(--r-sm);
  border: 1px solid var(--c-border-strong);
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
}
.sn-btn:hover {
  border-color: var(--c-accent);
  color: var(--c-accent);
}
.sn-btn.primary {
  background: var(--c-accent);
  border-color: var(--c-accent);
  color: #fff;
}
.sn-btn:disabled {
  opacity: 0.6;
}

.sn-foot {
  padding: 8px 12px;
  border-top: 1px solid var(--c-border-subtle);
  font-size: 11px;
  color: var(--c-text-tertiary);
}
</style>
