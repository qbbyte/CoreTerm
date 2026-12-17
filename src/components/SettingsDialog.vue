<script setup lang="ts">
/**
 * 设置弹窗外壳：左栏分组导航 + 右栏内容。
 *
 * 三个分组各自是独立组件（settings/ 目录），这里只管开关与切页；
 * 遮罩、Esc、焦点圈定由 common/ModalDialog.vue 统一处理。
 * 面板样式全部在 settings/settings.css，卡片类名用 `.sd`，其余规则都以它为前缀，
 * 与其它弹窗的类名互不干扰。
 */

import { onMounted, ref } from "vue";
import { getVersion } from "@tauri-apps/api/app";
import { HardDrive, KeyRound, Keyboard, SquareTerminal, Type, X } from "lucide-vue-next";
import { store } from "../store";
import ModalDialog from "./common/ModalDialog.vue";
import SettingsData from "./settings/SettingsData.vue";
import SettingsKeys from "./settings/SettingsKeys.vue";
import SettingsLogin from "./settings/SettingsLogin.vue";
import SettingsLook from "./settings/SettingsLook.vue";
import SettingsSshKeys from "./settings/SettingsSshKeys.vue";

type TabId = "look" | "login" | "sshkeys" | "data" | "keys";

const TABS: { id: TabId; label: string; icon: unknown }[] = [
  { id: "look", label: "外观", icon: Type },
  { id: "login", label: "登录", icon: SquareTerminal },
  { id: "sshkeys", label: "密钥", icon: KeyRound },
  { id: "data", label: "数据", icon: HardDrive },
  { id: "keys", label: "快捷键", icon: Keyboard },
];

const TITLES: Record<TabId, string> = {
  look: "外观",
  login: "登录",
  sshkeys: "SSH 密钥",
  data: "数据",
  keys: "快捷键",
};

const tab = ref<TabId>("look");

// 左栏页脚显示版本号：问 Tauri（读的是打包进来的 tauri.conf.json），不再写死字面量 ——
// 写死的那份 0.1.0 每次发版都会忘改。浏览器里跑（没有 Tauri）时回落到当前版本。
const version = ref("0.2.0");
onMounted(async () => {
  version.value = await getVersion().catch(() => "0.2.0");
});

function close() {
  store.ui.settingsOpen = false;
}
</script>

<template>
  <ModalDialog
    :open="store.ui.settingsOpen"
    variant="solid"
    width="760px"
    height="600px"
    :z-index="60"
    class="sd"
    aria-label="设置"
    @close="close"
  >
    <!-- 左栏：分组导航 -->
    <aside class="side">
      <div class="side-brand">设置</div>
      <nav class="side-list">
        <button
          v-for="t in TABS"
          :key="t.id"
          class="side-i"
          :class="[`tone-${t.id}`, { on: tab === t.id }]"
          @click="tab = t.id"
        >
          <span class="side-ico">
            <component :is="t.icon" :size="13" :stroke-width="1.5" />
          </span>
          <span class="side-label">{{ t.label }}</span>
        </button>
      </nav>
      <div class="side-foot tabular">CoreTerm {{ version }}</div>
    </aside>

    <!-- 右栏：当前分组内容 -->
    <div class="main">
      <header class="main-head">
        <span class="main-title">{{ TITLES[tab] }}</span>
        <button class="close" title="关闭（Esc）" @click="close">
          <X :size="15" :stroke-width="1.5" />
        </button>
      </header>

      <div class="main-body">
        <SettingsLook v-if="tab === 'look'" />
        <SettingsLogin v-else-if="tab === 'login'" />
        <SettingsSshKeys v-else-if="tab === 'sshkeys'" />
        <SettingsData v-else-if="tab === 'data'" />
        <SettingsKeys v-else />

        <div class="foot-note">设置即时保存，无需确认</div>
      </div>
    </div>
  </ModalDialog>
</template>
