<script setup lang="ts">
/**
 * 设置 · 外观：终端配色、字体、字号，附一块等宽预览。
 * 三张卡都在同一个滚动区里，改动即时落到 store 并写入 localStorage。
 */

import { computed } from "vue";
import { ChevronRight, Moon, Palette, ServerCog, Sparkles, Sun, Type } from "lucide-vue-next";
import {
  FONT_CHOICES,
  UI_THEMES,
  setAutoSuggest,
  setOsIconBrand,
  setTermFont,
  setTermTheme,
  setUiTheme,
  store,
} from "../../store";

const isDark = computed(() => store.ui.termTheme === "dark");
const uiLabel = computed(() => UI_THEMES.find((t) => t.id === store.ui.uiTheme)?.label ?? "浅色");

/** 字号滑杆的填充比例，用于自绘轨道 */
const sizePct = computed(() => {
  const v = store.ui.termFont.size;
  return `${Math.min(100, Math.max(0, ((v - 11) / 9) * 100))}%`;
});

const previewStyle = computed(() => ({
  fontFamily: `"${store.ui.termFont.family}",Consolas,ui-monospace,monospace`,
  fontSize: `${store.ui.termFont.size}px`,
}));

function toggleTheme() {
  setTermTheme(isDark.value ? "light" : "dark");
}
</script>

<template>
  <div class="sec">界面</div>
  <div class="card">
    <div class="srow srow-stack">
      <div class="srow-main">
        <span class="sico"><Palette :size="12" :stroke-width="1.5" /></span>
        <span class="slabel">主题</span>
        <span class="sval">{{ uiLabel }}</span>
      </div>
      <div class="themes">
        <button
          v-for="t in UI_THEMES"
          :key="t.id"
          class="theme"
          :class="{ on: store.ui.uiTheme === t.id }"
          :title="t.label"
          :aria-pressed="store.ui.uiTheme === t.id"
          @click="setUiTheme(t.id)"
        >
          <span
            class="sw"
            :style="{ '--sw-bg': t.bg, '--sw-bd': t.border, '--sw-ac': t.accent }"
            aria-hidden="true"
          >
            <i></i>
          </span>
          <span class="tl">{{ t.label }}</span>
        </button>
      </div>
    </div>

    <div class="srow">
      <span class="sico"><ServerCog :size="12" :stroke-width="1.5" /></span>
      <span class="slabel">主机图标</span>
      <span class="sval">{{ store.ui.osIconBrand ? "系统品牌色" : "跟随分组" }}</span>
      <button
        class="switch"
        :class="{ on: store.ui.osIconBrand }"
        role="switch"
        :aria-checked="store.ui.osIconBrand"
        title="主机列表按远端系统显示图标；这里决定用各家 logo 的主色还是分组的统一色"
        @click="setOsIconBrand(!store.ui.osIconBrand)"
      >
        <i></i>
      </button>
    </div>
  </div>

  <div class="sec">终端</div>
  <div class="card">
    <button class="srow" @click="toggleTheme">
      <span class="sico">
        <component :is="isDark ? Moon : Sun" :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">配色方案</span>
      <span class="sval">{{ isDark ? "深色" : "浅色 · Solarized" }}</span>
      <ChevronRight class="chev" :size="14" :stroke-width="1.5" />
    </button>

    <label class="srow">
      <span class="sico">
        <Type :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">字体</span>
      <select
        class="select"
        :value="store.ui.termFont.family"
        @change="setTermFont({ family: ($event.target as HTMLSelectElement).value })"
      >
        <option v-for="f in FONT_CHOICES" :key="f" :value="f">{{ f }}</option>
      </select>
    </label>

    <div class="srow srow-stack">
      <div class="srow-main">
        <span class="sico">
          <span class="size-glyph">A</span>
        </span>
        <span class="slabel">字号</span>
        <span class="sval tabular">{{ store.ui.termFont.size }} px</span>
      </div>
      <input
        class="range"
        type="range"
        min="11"
        max="20"
        step="0.5"
        :style="{ '--p': sizePct }"
        :value="store.ui.termFont.size"
        @input="setTermFont({ size: Number(($event.target as HTMLInputElement).value) })"
      />
    </div>

    <div class="srow">
      <span class="sico">
        <Sparkles :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">命令联想</span>
      <span class="sval">按历史补灰字 · → 接受</span>
      <button
        class="switch"
        :class="{ on: store.ui.autoSuggest }"
        role="switch"
        :aria-checked="store.ui.autoSuggest"
        @click="setAutoSuggest(!store.ui.autoSuggest)"
      >
        <i></i>
      </button>
    </div>
  </div>

  <div class="sec">预览</div>
  <div class="card">
    <div class="preview" :class="{ 'preview-dark': isDark }">
      <div class="pv-line" :style="previewStyle">
        <span class="pv-host">root@VM-0-4-centos</span><span class="pv-dim">:~# </span
        ><span>ls -al</span>
      </div>
      <div class="pv-line pv-dim" :style="previewStyle">
        drwxr-xr-x&nbsp;&nbsp;2 root root 4096 Dec&nbsp;&nbsp;8 10:24 www
      </div>
      <div class="pv-line pv-dim" :style="previewStyle">
        -rw-r--r--&nbsp;&nbsp;1 root root 1256 Dec&nbsp;&nbsp;8 09:51 app.log
      </div>
    </div>
  </div>

  <p class="note">
    本机实测只有 Cascadia Mono / Cascadia Code / Consolas，选其他字体会回退到系统等宽字体。
    字号改动立即生效，并重新计算终端列数。
  </p>
</template>

<style scoped>
/* 主题色卡：底色小样 + 强调色点，选中的加一圈强调色环与浅色底 */
.themes {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 10px;
}
.theme {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 30px;
  padding: 0 11px 0 8px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-md);
  background: var(--c-bg-surface);
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  transition:
    background var(--dur-fast) var(--ease),
    border-color var(--dur-fast) var(--ease),
    color var(--dur-fast) var(--ease),
    box-shadow var(--dur-fast) var(--ease);
}
.theme:hover {
  background: var(--c-bg-hover);
  border-color: var(--c-border-strong);
  color: var(--c-text-primary);
}
.theme:active {
  background: var(--c-press);
}
.theme.on {
  border-color: var(--c-accent);
  background: var(--c-accent-soft);
  color: var(--c-accent);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--c-accent) 22%, transparent);
}
.theme.on .tl {
  font-weight: 500;
}
/* 小样：16px 的圆角方块，内嵌一个 6px 强调色圆点 */
.sw {
  display: grid;
  place-items: center;
  width: 16px;
  height: 16px;
  flex: 0 0 auto;
  border: 1px solid var(--sw-bd);
  border-radius: 5px;
  background: var(--sw-bg);
  box-shadow: inset 0 0 0 0.5px rgb(0 0 0 / 4%);
}
.sw i {
  display: block;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--sw-ac);
}
.theme.on .sw {
  box-shadow:
    inset 0 0 0 0.5px rgb(0 0 0 / 4%),
    0 0 0 2px var(--c-bg-surface);
}
</style>
