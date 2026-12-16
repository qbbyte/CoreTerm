import js from "@eslint/js";
import pluginVue from "eslint-plugin-vue";
import tseslint from "typescript-eslint";
import prettier from "eslint-config-prettier";
import globals from "globals";

/**
 * 前端静态检查：ESLint（JS 推荐集 + TypeScript 推荐集 + Vue 推荐集），
 * 末位接 eslint-config-prettier 关闭所有与 Prettier 冲突的格式类规则。
 *
 * 只收 correctness 级别的规则，不启用需要类型信息的规则 —— 类型问题交给
 * `vue-tsc --noEmit`，这里保持几秒内跑完，不拖慢 CI。
 */
export default tseslint.config(
  {
    ignores: [
      "dist/**",
      "node_modules/**",
      "src-tauri/**",
      "public/**",
      "assets/**",
      ".screenshots/**",
    ],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  ...pluginVue.configs["flat/recommended"],
  {
    files: ["**/*.js", "**/*.mjs", "**/*.ts", "**/*.vue"],
    languageOptions: {
      // 渲染进程代码：window / document / crypto / DOM 事件类型都来自浏览器环境
      globals: { ...globals.browser },
    },
  },
  {
    files: ["scripts/**/*.mjs"],
    languageOptions: {
      globals: { ...globals.node },
    },
  },
  {
    files: ["**/*.vue"],
    languageOptions: {
      parserOptions: {
        parser: tseslint.parser,
        extraFileExtensions: [".vue"],
      },
    },
  },
  {
    rules: {
      // 组件文件名允许单词（Views/ 下已有 Home 之类命名），不强制多词
      "vue/multi-word-component-names": "off",
      // 模板里属性换行、标签顺序交给 Prettier / 编辑器，不作为报错
      "vue/max-attributes-per-line": "off",
      "vue/singleline-html-element-content-newline": "off",
      "vue/html-self-closing": "off",
      "vue/attributes-order": "off",
      // TS 的可选 prop 缺省就是 undefined（如 SysRing 的 tone：不传按分档自动算），
      // 强行补 default 反而改变语义
      "vue/require-default-prop": "off",
      // 只拦「直接改写 prop 本身」，允许改 prop 对象的字段：
      // ConnectForm 是父级 ref 对象，多个子组件共编辑同一份表单是既有约定
      "vue/no-mutating-props": ["error", { shallowOnly: true }],
      // Tauri 命令返回值与事件 payload 有既定的 snake_case 字段
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_", caughtErrors: "none" },
      ],
    },
  },
  prettier
);
