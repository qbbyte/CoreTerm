<script setup lang="ts">
/**
 * 交互式认证弹窗：服务端要一次性口令 / 二次验证时出现。
 *
 * 这一层不能省：keyboard-interactive 的问答由服务端驱动 —— 问几轮、问几条、
 * 哪条要回显都由它决定，前端没法用固定表单预先排好，只能把问题原样交出来
 * 等人回答。答案只活在这次连接里，不写凭据库：验证码本来就是一次性的，
 * 存下来既没用也不安全。
 */

import { computed, ref, watch } from "vue";
import { ShieldCheck, X } from "lucide-vue-next";
import { sshAuthReply } from "../api/ssh";
import { store } from "../store";
import { errText } from "../utils/error";
import ModalDialog from "./common/ModalDialog.vue";

const answers = ref<string[]>([]);
const busy = ref(false);
const err = ref("");

const prompt = computed(() => store.authPrompt);
const items = computed(() => prompt.value?.prompts ?? []);
const target = computed(() =>
  prompt.value ? `${prompt.value.user}@${prompt.value.host}:${prompt.value.port}` : ""
);

watch(prompt, (p) => {
  // 新一轮提问（同一台机器的第二因子）要清空上一轮输入，不能把上次的答案带进去
  answers.value = p ? p.prompts.map(() => "") : [];
  err.value = "";
  busy.value = false;
});

/** 空答案一律拦下：空着提交等于替用户瞎猜，服务端也只会再拒一次 */
const canSubmit = computed(
  () => !!prompt.value && !busy.value && answers.value.every((a) => a.trim().length > 0)
);

async function submit() {
  const p = prompt.value;
  if (!p || !canSubmit.value) return;
  busy.value = true;
  err.value = "";
  try {
    await sshAuthReply(
      p.requestId,
      answers.value.map((a) => a.trim())
    );
    store.authPrompt = null;
  } catch (e) {
    // 超时或连接已放弃时后端会拒绝这次回答，提示留在弹窗里，用户还能取消
    err.value = errText(e, "提交失败，请重试");
  } finally {
    busy.value = false;
  }
}

/** 关掉弹窗等于放弃验证：后端立刻把连接判为失败，不会挂着空等 */
function cancel() {
  const p = prompt.value;
  store.authPrompt = null;
  if (p) void sshAuthReply(p.requestId, null).catch(() => {});
}
</script>

<template>
  <ModalDialog
    :open="!!prompt"
    width="400px"
    :z-index="130"
    mask-trigger="mousedown"
    aria-label="身份验证"
    @close="cancel"
  >
    <header class="apd-head">
      <ShieldCheck :size="15" :stroke-width="1.5" class="apd-ico" />
      <span class="apd-title">身份验证</span>
      <span class="apd-host ellipsis" :title="target">{{ target }}</span>
      <button class="apd-close" title="取消（Esc）" @click="cancel">
        <X :size="15" :stroke-width="1.5" />
      </button>
    </header>

    <div v-if="prompt" class="apd-body">
      <p class="apd-lead">
        服务器要求进一步验证{{ prompt.name ? `（${prompt.name}）` : "" }}。
      </p>
      <p v-if="prompt.instructions" class="apd-inst">{{ prompt.instructions }}</p>

      <label v-for="(item, i) in items" :key="i" class="apd-field">
        <span class="apd-label">{{ item.text }}</span>
        <input
          v-model="answers[i]"
          class="apd-input"
          :type="item.echo ? 'text' : 'password'"
          :data-autofocus="i === 0 ? '' : undefined"
          autocomplete="one-time-code"
          spellcheck="false"
          @keydown.enter="submit"
        />
      </label>

      <p v-if="err" class="apd-err">{{ err }}</p>

      <p class="apd-note">答案只用于这一次连接，不会写进凭据库。</p>
    </div>

    <footer class="apd-foot">
      <button class="btn-ghost" @click="cancel">取消</button>
      <button class="btn-primary" :disabled="!canSubmit" @click="submit">
        {{ busy ? "验证中…" : "验证" }}
      </button>
    </footer>
  </ModalDialog>
</template>

<style scoped>
/* 外壳（遮罩、卡片、Esc、焦点圈定）走 components/common/ModalDialog.vue */
.apd-head {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: 44px;
  padding: 0 var(--pad-dialog-x);
  border-bottom: 1px solid var(--c-border-subtle);
}
.apd-ico {
  color: var(--c-accent);
}
.apd-title {
  flex: 0 0 auto;
  font-size: var(--fs-14);
  font-weight: 600;
}
.apd-host {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.apd-close {
  flex: 0 0 auto;
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
}
.apd-close:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

.apd-body {
  display: flex;
  flex-direction: column;
  gap: var(--s-3);
  padding: var(--s-3) var(--pad-dialog-x) var(--s-2);
}

.apd-lead {
  margin: 0;
  font-size: var(--fs-12);
  line-height: 1.6;
  color: var(--c-text-secondary);
}

.apd-inst {
  margin: 0;
  padding: 6px 8px;
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
  font-size: var(--fs-11);
  line-height: 1.6;
  color: var(--c-text-secondary);
  white-space: pre-wrap;
}

.apd-field {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.apd-label {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.apd-input {
  height: 32px;
  padding: 0 9px;
  border: 1px solid var(--c-field-border);
  border-radius: var(--r-sm);
  background: var(--c-field-bg);
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.apd-input:focus {
  outline: none;
  border-color: var(--c-accent);
  box-shadow: 0 0 0 3px var(--c-accent-soft);
}

.apd-err {
  margin: 0;
  padding: 6px 8px;
  border-radius: var(--r-sm);
  background: var(--c-danger-soft);
  color: var(--c-danger);
  font-size: var(--fs-11);
  line-height: 1.5;
}

.apd-note {
  margin: 0;
  font-size: 10px;
  line-height: 1.6;
  color: var(--c-text-disabled);
}

.apd-foot {
  display: flex;
  justify-content: flex-end;
  gap: var(--s-2);
  padding: var(--s-2) var(--pad-dialog-x) var(--s-3);
}
</style>
