import { createApp } from "vue";
import App from "./App.vue";

import "../design-system/tokens.css";
import "../design-system/glass.css";
import "virtual:uno.css";
import "./styles/app.css";
import "./styles/modal.css";
import "./components/settings/settings.css";
import "./components/sftp/sftp.css";
import "./components/terminal/terminal.css";

import { applyUiTheme, store } from "./store";
import { pushLog } from "./stores/eventlog";

// 主题在挂载前写进 <html>，避免首帧先画浅色再跳成深色
applyUiTheme(store.ui.uiTheme);

const app = createApp(App);

// 全局错误兜底：组件渲染/事件处理里抛出的异常、没人接的 Promise 拒绝、
// 普通脚本错误，统统落到事件日志（设置 → 日志里能翻到），
// 不让界面白屏或静默失效得像什么都没发生。控制台照常打印一份方便调试。
function reportError(scope: string, detail: unknown) {
  const text = detail instanceof Error ? detail.message : String(detail);
  pushLog("error", scope, text);
  console.error(`[${scope}]`, detail);
}

app.config.errorHandler = (err, _instance, info) => {
  reportError("Vue", `${info}：${err instanceof Error ? err.message : String(err)}`);
};

window.addEventListener("error", (e) => {
  reportError("脚本", e.message || e.error || "未知脚本错误");
});

window.addEventListener("unhandledrejection", (e) => {
  reportError("Promise", e.reason);
});

app.mount("#app");

/**
 * 开发期句柄：截图和布局调试时可以直接往 store 里塞数据，看真实渲染效果。
 * 生产构建里 `import.meta.env.DEV` 恒为 false，这一块会被整段摇掉。
 */
if (import.meta.env.DEV) {
  (window as unknown as { __coreterm?: unknown }).__coreterm = { store };
}
