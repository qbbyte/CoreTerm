import { defineConfig } from "unocss";
import base from "./design-system/unocss.config";

// 复用 design-system 的主题与 shortcuts，仅补充内容扫描范围
export default defineConfig({
  ...base,
  content: {
    pipeline: {
      include: [/\.(vue|ts|html)($|\?)/],
    },
  },
});
