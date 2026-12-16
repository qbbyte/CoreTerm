import { defineConfig, presetUno, presetAttributify } from "unocss";

/**
 * CoreTerm · UnoCSS 配置（仅浅色主题）
 * 与 design-system/tokens.css 一一对应，改色只改 tokens.css 的来源变量。
 */
export default defineConfig({
  presets: [presetUno(), presetAttributify()],
  theme: {
    colors: {
      bg: {
        base: "#eef2f8",
        subtle: "#f5f8fc",
        surface: "#ffffff",
        elevated: "#ffffff",
        hover: "#f0f4fa",
        active: "#eaf0ff",
        sunken: "#e9eff7",
      },
      line: {
        DEFAULT: "#e3e8f0",
        strong: "#d3dbe7",
        focus: "#2f6bff",
      },
      text: {
        primary: "#1c2430",
        secondary: "#6b7a8f",
        tertiary: "#8e9aab",
        disabled: "#a6b1c2",
        inverse: "#ffffff",
      },
      accent: {
        DEFAULT: "#2f6bff",
        hover: "#1f5bef",
        active: "#1a4fd6",
        soft: "#eaf0ff",
        "soft-hover": "#dde8ff",
      },
      success: { DEFAULT: "#1a7f37", soft: "#e6f4ea" },
      warning: { DEFAULT: "#9a6700", soft: "#fff6e0" },
      danger: { DEFAULT: "#cf222e", soft: "#fdeced", hover: "#b81b26" },
    },
    fontFamily: {
      ui: '"Inter","PingFang SC","Microsoft YaHei",system-ui,sans-serif',
      mono: '"JetBrains Mono","Maple Mono","Cascadia Code",ui-monospace,monospace',
    },
    borderRadius: {
      xs: "4px",
      sm: "6px",
      md: "8px",
      lg: "12px",
      xl: "16px",
    },
    boxShadow: {
      glass: "inset 0 1px 0 rgba(255,255,255,.9), 0 0 0 1px rgba(28,36,48,.08)",
      raised:
        "inset 0 1px 0 rgba(255,255,255,.9), 0 0 0 1px rgba(28,36,48,.08), 0 8px 32px rgba(28,42,66,.12)",
      sm: "0 2px 8px rgba(28,42,66,.08)",
    },
    transitionDuration: {
      fast: "120ms",
      base: "160ms",
    },
  },

  shortcuts: {
    /* 布局 */
    "app-shell": "h-screen w-screen overflow-hidden font-ui text-13 text-text-primary",
    sidebar: "w-260px shrink-0 flex flex-col overflow-hidden",
    "work-area": "flex-1 min-w-0 flex flex-col overflow-hidden",
    "sftp-pane": "w-380px shrink-0 flex flex-col overflow-hidden",
    "title-bar": "h-36px shrink-0 flex items-center px-3",
    "status-bar": "h-24px shrink-0 flex items-center px-3 text-11 text-text-secondary",

    /* 玻璃层由 design-system/glass.css 提供（含 backdrop-filter 与 mask 描边），
       这里不重复定义，直接组合类名使用：class="glass glass-edge" */

    /* 行 */
    "row-tree":
      "h-28px flex items-center gap-2 pl-3 pr-2 rounded-sm cursor-default hover:bg-bg-hover",
    "row-tree-active": "bg-bg-active text-text-primary",
    "row-file": "h-26px flex items-center gap-2 px-3 tabular-nums hover:bg-bg-hover",
    "row-file-active": "bg-bg-active",

    /* 控件 */
    btn: "h-30px px-3 inline-flex items-center justify-center gap-1.5 rounded-sm text-13 transition-colors duration-120",
    /* 颜色一律走 CSS 变量：写死 #2f6bff / #fff 会在深色主题下变成浅底白字，
       ring 也会留下一圈与主题无关的亮描边 */
    "btn-primary":
      "btn bg-[var(--c-accent)] text-[var(--c-on-accent)] hover:bg-[var(--c-accent-hover)] active:bg-[var(--c-accent-active)]",
    "btn-ghost":
      "btn bg-transparent ring-1 ring-[var(--c-field-border)] text-[var(--c-text-secondary)] hover:bg-[var(--c-bg-hover)] hover:text-[var(--c-text-primary)]",
    "btn-danger": "btn bg-transparent text-danger ring-1 ring-danger/40 hover:bg-danger-soft",
    tag: "h-20px px-1.5 inline-flex items-center rounded-xs text-11",
    "tag-success": "tag bg-success-soft text-success",
    "tag-warning": "tag bg-warning-soft text-warning",
    "tag-danger": "tag bg-danger-soft text-danger",

    /* 状态点 */
    dot: "w-1.5 h-1.5 rounded-full shrink-0",
    "dot-online": "dot bg-success",
    "dot-connecting": "dot bg-warning animate-pulse",
    "dot-offline": "dot bg-text-disabled",
  },

  rules: [
    [/^text-(\d+)$/, ([, d]) => ({ "font-size": `${d}px`, "line-height": "1.5" })],
    ["tabular-nums", { "font-variant-numeric": "tabular-nums" }],
    ["ease-out-quint", { "transition-timing-function": "cubic-bezier(.22,.61,.36,1)" }],
  ],

  safelist: ["app-shell"],
});
