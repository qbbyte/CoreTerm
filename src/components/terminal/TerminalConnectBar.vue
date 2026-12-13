<script setup lang="ts">
/**
 * 未连接时显示在终端上方的连接栏：用户名、主机、端口、密码或私钥。
 * 连上之后整体 display:none，而不是销毁，避免断开重连时输入框状态被重置。
 */
import { KeyRound } from "lucide-vue-next";
import type { ConnectForm } from "./useConnection";

withDefaults(
  defineProps<{
    form: ConnectForm;
    authType: "password" | "key" | "agent";
    remember: boolean;
    busy: boolean;
    hidden: boolean;
    /** 本地终端：非空时只显示 shell 名与启动按钮，不出主机 / 密码输入框 */
    localShell?: string;
  }>(),
  { localShell: "" }
);

const emit = defineEmits<{ connect: []; toggleRemember: [] }>();
</script>

<template>
  <div class="connect-bar" :class="{ 'connect-bar-hidden': hidden }">
    <template v-if="localShell">
      <span class="f f-agent">本机 · {{ localShell }}</span>
      <span class="grow"></span>
      <button class="btn-primary btn-tiny" :disabled="busy" @click="emit('connect')">
        {{ busy ? "启动中…" : "启动" }}
      </button>
    </template>
    <template v-else>
    <input v-model="form.user" class="f f-user" placeholder="用户名" spellcheck="false" />
    <span class="at">@</span>
    <input v-model="form.host" class="f f-host" placeholder="主机地址" spellcheck="false" />
    <span class="colon">:</span>
    <input
      v-model.number="form.port"
      class="f f-port tabular"
      placeholder="22"
      spellcheck="false"
    />
    <template v-if="authType === 'password'">
      <input
        v-model="form.password"
        type="password"
        class="f f-pwd"
        placeholder="密码"
        @keyup.enter="emit('connect')"
      />
      <button
        class="key-btn"
        :class="{ 'key-on': remember }"
        :title="remember ? '已记住密码（存入系统凭据库），点击取消' : '记住密码（存入系统凭据库）'"
        @click="emit('toggleRemember')"
      >
        <KeyRound :size="13" :stroke-width="1.5" />
      </button>
    </template>
    <template v-else-if="authType === 'key'">
      <input v-model="form.keyPath" class="f f-key" placeholder="私钥路径" spellcheck="false" />
      <input
        v-model="form.passphrase"
        type="password"
        class="f f-pass"
        placeholder="私钥口令（可空）"
        @keyup.enter="emit('connect')"
      />
    </template>
    <span v-else class="f f-agent">使用系统 ssh-agent</span>
    <button class="btn-primary btn-tiny" :disabled="busy" @click="emit('connect')">
      {{ busy ? "连接中…" : "连接" }}
    </button>
    </template>
  </div>
</template>
