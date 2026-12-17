#!/usr/bin/env node
/**
 * 前端 JS 产物体积守卫：gzip 后总字节数超过预算就让 CI 失败。
 *
 * 为什么要有：vendor 拆分（xterm / vue / tauri / icons）已经把包切开了，
 * 但没有守卫时任何一次「顺手多引一个依赖」都能悄悄把包涨回去。
 * 预算留了余量，正常迭代不会触发；真需要放宽就显式改这里，
 * 让体积变化成为一次被看见的决定。
 *
 * 2026-12 从 320 提到 500：318.6 KB 时余量只剩 1.4 KB，任何一个新弹窗都会撞线，
 * 而按现在的拆分粒度（最大分片 xterm 110 KB gzip / 主包 133 KB）再切一刀能省的不多、
 * 反而会把首屏要用的东西推后加载。500 是「够再写几个功能，但仍然会拦住误引整包」
 * 的位置：真涨到 500 说明该重新看拆分了。
 *
 * 用法：node scripts/check-bundle-size.mjs [dist 目录] [预算 KB]
 */
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

const DIST = process.argv[2] ?? "dist";
const BUDGET_KB = Number(process.argv[3] ?? process.env.BUNDLE_BUDGET_KB ?? 500);
const ASSETS = join(DIST, "assets");

let raw = 0;
let gz = 0;
const rows = [];

for (const name of readdirSync(ASSETS)) {
  if (!name.endsWith(".js")) continue;
  const buf = readFileSync(join(ASSETS, name));
  const g = gzipSync(buf, { level: 9 }).length;
  raw += buf.length;
  gz += g;
  rows.push({ name, raw: buf.length, gz: g });
}

if (rows.length === 0) {
  console.error(`✗ ${ASSETS} 下没有 JS 产物，先跑 npm run build`);
  process.exit(1);
}

rows.sort((a, b) => b.gz - a.gz);
const kb = (n) => `${(n / 1024).toFixed(1)} KB`;
for (const r of rows)
  console.log(`  ${kb(r.gz).padStart(9)} gz  ${kb(r.raw).padStart(9)}  ${r.name}`);

const totalKb = gz / 1024;
console.log(`\nJS 合计：${kb(raw)} 原始 / ${kb(gz)} gzip，预算 ${BUDGET_KB} KB（gzip）`);

if (totalKb > BUDGET_KB) {
  console.error(`✗ JS 产物超出预算 ${(totalKb - BUDGET_KB).toFixed(1)} KB`);
  process.exit(1);
}
console.log("✓ 在预算内");
