<script setup lang="ts">
/**
 * 权限 / 属主：rwx 可视化 + 八进制并排，改的是同一份 mode。
 *
 * 只把「用户真的动过」的字段发出去 —— 只改权限却顺手发一遍属主，
 * 在非 root 账户上会被服务端整条拒掉，用户会以为连权限也改不了。
 * 服务端报错原样显示，不做「假装成功」。
 */

import { computed, ref, watch } from "vue";
import { Lock, X } from "lucide-vue-next";
import { applyRemoteAttrs, fetchRemoteAttrs } from "../../store";
import type { RemoteAttrs } from "../../types";
import { errText } from "../../utils/error";
import ModalDialog from "../common/ModalDialog.vue";

const props = defineProps<{
  open: boolean;
  path: string;
  name: string;
}>();

const emit = defineEmits<{ close: [] }>();

const attrs = ref<RemoteAttrs | null>(null);
const mode = ref(0o644);
const uid = ref("");
const gid = ref("");
const loading = ref(false);
const busy = ref(false);
const err = ref("");
const done = ref("");

const WHO = ["属主", "同组", "其他"];
const BITS = [
  { ch: "r", bit: 0o400 },
  { ch: "w", bit: 0o200 },
  { ch: "x", bit: 0o100 },
];

/** 三组各三位，从高到低 */
function bitOf(who: number, i: number) {
  return BITS[i].bit >> (who * 3);
}

const octText = computed(() => mode.value.toString(8).padStart(3, "0"));
const permText = computed(
  () =>
    ["-", "d"][+!!attrs.value?.dir] +
    [0, 1, 2]
      .map((w) =>
        [
          mode.value & bitOf(w, 0) ? "r" : "-",
          mode.value & bitOf(w, 1) ? "w" : "-",
          mode.value & bitOf(w, 2) ? "x" : "-",
        ].join("")
      )
      .join("")
);

/** 只在用户改过某项时才发，比较基准是打开时读到的值 */
const patch = computed(() => {
  const a = attrs.value;
  if (!a) return { mode: null, uid: null, gid: null };
  const m = mode.value === a.mode ? null : mode.value;
  const u = uid.value.trim() === String(a.uid) ? null : Number(uid.value.trim());
  const g = gid.value.trim() === String(a.gid) ? null : Number(gid.value.trim());
  return {
    mode: m,
    uid: u !== null && Number.isInteger(u) && u >= 0 ? u : null,
    gid: g !== null && Number.isInteger(g) && g >= 0 ? g : null,
  };
});

const dirty = computed(
  () => patch.value.mode !== null || patch.value.uid !== null || patch.value.gid !== null
);
const valid = computed(() => {
  const a = attrs.value;
  if (!a) return false;
  const badUid = uid.value.trim() !== String(a.uid) && !/^\d+$/.test(uid.value.trim());
  const badGid = gid.value.trim() !== String(a.gid) && !/^\d+$/.test(gid.value.trim());
  return !badUid && !badGid;
});

const why = computed(() => {
  if (busy.value) return "处理中…";
  if (!dirty.value) return "没有改动";
  if (!valid.value) return "uid / gid 只能是数字";
  return "";
});

function toggle(who: number, i: number) {
  mode.value ^= bitOf(who, i);
}
function has(who: number, i: number) {
  return !!(mode.value & bitOf(who, i));
}

function onOct(ev: Event) {
  const raw = (ev.target as HTMLInputElement).value.replace(/^0+/, "");
  if (!/^[0-7]{0,4}$/.test(raw)) return;
  mode.value = raw ? parseInt(raw, 8) : 0;
}

async function load() {
  loading.value = true;
  err.value = "";
  done.value = "";
  try {
    const a = await fetchRemoteAttrs(props.path);
    attrs.value = a;
    mode.value = a.mode;
    uid.value = String(a.uid);
    gid.value = String(a.gid);
  } catch (e) {
    attrs.value = null;
    err.value = errText(e, "读取属性失败");
  } finally {
    loading.value = false;
  }
}

async function submit() {
  if (!dirty.value || !valid.value || busy.value) return;
  busy.value = true;
  err.value = "";
  try {
    const p = patch.value;
    const next = await applyRemoteAttrs(props.path, p.mode, p.uid, p.gid);
    attrs.value = next;
    mode.value = next.mode;
    uid.value = String(next.uid);
    gid.value = String(next.gid);
    done.value = "已应用";
  } catch (e) {
    err.value = errText(e, "修改失败");
  } finally {
    busy.value = false;
  }
}

watch(
  () => props.open,
  (o) => {
    if (o) void load();
  },
  { immediate: true }
);
</script>

<template>
  <ModalDialog
    :open="props.open"
    width="420px"
    aria-label="权限与属主"
    :z-index="110"
    mask-trigger="mousedown"
    teleport
    @close="emit('close')"
  >
    <header class="pd-head">
      <Lock class="pd-ico" :size="14" :stroke-width="1.5" />
      <span class="pd-title">权限与属主</span>
      <span class="pd-sub" :title="props.path">{{ props.name }}</span>
      <button class="close" title="关闭（Esc）" @click="emit('close')">
        <X :size="15" :stroke-width="1.5" />
      </button>
    </header>

    <div class="pd-body">
      <p class="path mono" :title="props.path">{{ props.path }}</p>

      <p v-if="loading" class="muted">读取中…</p>

      <template v-else-if="attrs">
        <div class="row">
          <span class="label">权限</span>
          <span class="perm mono">{{ permText }}</span>
          <span class="oct">
            <span class="oct-pre">0</span>
            <input
              class="oct-in mono"
              :value="octText"
              maxlength="4"
              spellcheck="false"
              inputmode="numeric"
              title="八进制，可直接输入 4 位（含 setuid/setgid/sticky）"
              @input="onOct"
            />
          </span>
        </div>

        <div class="rwx">
          <div v-for="(w, wi) in WHO" :key="w" class="rwx-row">
            <span class="rwx-who">{{ w }}</span>
            <button
              v-for="(b, i) in BITS"
              :key="b.ch"
              class="bit"
              :class="{ on: has(wi, i) }"
              :title="`切换${w}的${b.ch === 'r' ? '读' : b.ch === 'w' ? '写' : '执行'}`"
              @click="toggle(wi, i)"
            >
              {{ b.ch }}
            </button>
          </div>
        </div>

        <div class="row">
          <span class="label">属主</span>
          <span class="who mono" :title="attrs.user || '服务端未返回用户名'">
            {{ attrs.user || "—" }}
          </span>
          <label class="num">
            <span class="num-k">uid</span>
            <input v-model="uid" class="num-in mono" spellcheck="false" inputmode="numeric" />
          </label>
        </div>

        <div class="row">
          <span class="label">属组</span>
          <span class="who mono" :title="attrs.group || '服务端未返回组名'">
            {{ attrs.group || "—" }}
          </span>
          <label class="num">
            <span class="num-k">gid</span>
            <input v-model="gid" class="num-in mono" spellcheck="false" inputmode="numeric" />
          </label>
        </div>

        <p v-if="err" class="err">{{ err }}</p>
        <p v-else-if="done" class="ok">{{ done }}</p>

        <p class="note">
          改属主需要 root 或 sudo，普通账户由服务端直接拒绝，这里照原样报错。
          服务端若不给用户名，只能填数字 uid / gid。
        </p>
      </template>

      <p v-else class="err">{{ err }}</p>
    </div>

    <footer class="pd-foot">
      <span class="why">{{ why }}</span>
      <button class="btn-ghost" @click="emit('close')">取消</button>
      <button class="btn-primary" :disabled="!dirty || !valid || busy" @click="submit">应用</button>
    </footer>
  </ModalDialog>
</template>

<style scoped>
/* 外壳（遮罩、卡片、Esc、焦点圈定）走 components/common/ModalDialog.vue，这里只留内部布局 */
.pd-head {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: 46px;
  padding: 0 var(--pad-dialog-x);
  border-bottom: 1px solid var(--c-border-subtle);
}
.pd-ico {
  color: var(--c-accent);
}
.pd-title {
  font-size: var(--fs-15);
  font-weight: 600;
}
.pd-sub {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.close {
  flex: 0 0 auto;
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
}
.close:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

.pd-body {
  /* 卡片有 max-height：窗口矮时正文自己滚，底部按钮才不会被顶出视野 */
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: var(--s-3);
  padding: var(--s-3) var(--pad-dialog-x);
}

.path {
  margin: 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.muted {
  margin: 0;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}

.row {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  min-height: 30px;
}
.label {
  flex: 0 0 40px;
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.perm {
  flex: 1 1 auto;
  font-size: var(--fs-13);
  letter-spacing: 0.04em;
  color: var(--c-text-primary);
}

.oct {
  flex: 0 0 auto;
  display: inline-flex;
  align-items: center;
  height: 28px;
  padding: 0 6px;
  border: 1px solid var(--c-field-border);
  border-radius: var(--r-sm);
  background: var(--c-field-bg);
}
.oct:focus-within {
  border-color: var(--c-accent);
  box-shadow: 0 0 0 3px var(--c-accent-soft);
}
.oct-pre {
  font-family: var(--font-mono);
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}
.oct-in {
  width: 42px;
  height: 100%;
  border: none;
  background: transparent;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
  letter-spacing: 0.08em;
  text-align: center;
}
.oct-in:focus {
  outline: none;
}

.rwx {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-left: 48px;
}
.rwx-row {
  display: flex;
  align-items: center;
  gap: 4px;
}
.rwx-who {
  width: 34px;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.bit {
  width: 34px;
  height: 26px;
  border-radius: var(--r-sm);
  border: 1px solid var(--c-field-border);
  background: var(--c-field-bg);
  font-family: var(--font-mono);
  font-size: var(--fs-12);
  color: var(--c-text-disabled);
}
.bit:hover {
  border-color: var(--c-text-disabled);
}
.bit.on {
  border-color: transparent;
  background: var(--c-accent);
  color: var(--c-on-accent);
}

.who {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.num {
  flex: 0 0 auto;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 6px;
  border: 1px solid var(--c-field-border);
  border-radius: var(--r-sm);
  background: var(--c-field-bg);
}
.num:focus-within {
  border-color: var(--c-accent);
  box-shadow: 0 0 0 3px var(--c-accent-soft);
}
.num-k {
  font-size: 10px;
  color: var(--c-text-tertiary);
}
.num-in {
  width: 52px;
  height: 100%;
  border: none;
  background: transparent;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
  text-align: right;
}
.num-in:focus {
  outline: none;
}

.err {
  margin: 0;
  padding: 6px 8px;
  border-radius: var(--r-sm);
  background: var(--c-danger-soft);
  color: var(--c-danger);
  font-size: var(--fs-11);
  line-height: 1.5;
  word-break: break-word;
}
.ok {
  margin: 0;
  font-size: var(--fs-11);
  color: var(--c-success);
}

.note {
  margin: 0;
  font-size: 10px;
  line-height: 1.6;
  color: var(--c-text-disabled);
}

.pd-foot {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  gap: var(--s-2);
  padding: var(--s-2) var(--pad-dialog-x) var(--s-3);
}
.why {
  flex: 1 1 auto;
  font-size: 10px;
  color: var(--c-text-disabled);
}
</style>
