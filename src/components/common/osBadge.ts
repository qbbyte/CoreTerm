/**
 * 主机列表图标的配色：品牌色模式下取各家 logo 的主色，并保证在四套主题上都读得清。
 *
 * 品牌色是"原样照搬"不能用的：AlmaLinux 与 Apple 是纯黑 `#000000`，SUSE 的
 * `#0C322C` 几乎也是黑的，直接铺在夜色主题的 `#13131b` 上等于没有图标；反过来
 * Linux 的黄 `#FCC624` 压在浅色底上又太飘。所以统一把 HSL 的明度夹到一段区间里，
 * 色相与饱和度不动——认得出来是谁，同时四套主题都够对比。
 */

import { OS_GLYPHS, brandOf } from "./osGlyphs";

/** 浅色主题的底与目标对比度（WCAG 正文是 4.5，图标 3.0 起步，压到 2.8 保住品牌感） */
const LIGHT_BG = "#ffffff";
const LIGHT_TARGET = 2.8;
/** 深色主题的底（取深色与夜色两套的中间值）与目标对比度 */
const DARK_BG = "#1a1b26";
const DARK_TARGET = 3.0;

/**
 * 品牌色 → 当前主题下可用的颜色。
 *
 * 做法：保持色相与饱和度，只调明度——先夹进一个合理的带，再按 2% 一档往需要
 * 的方向推，直到对比度达标。纯黑（AlmaLinux / Apple）、近黑（SUSE）与过亮的
 * 黄（Linux）都能落回可读区间，而 Ubuntu 橙这类本来合格的色值原样保留。
 *
 * @param hex 品牌原色（`#RRGGBB`）
 * @param dark 是否深色主题（`dark` / `night`）
 */
export function readableBrand(hex: string, dark: boolean): string {
  const rgb = parseHex(hex);
  if (!rgb) return hex;
  const [h, s, l0] = toHsl(rgb);

  if (contrast(hex, dark ? DARK_BG : LIGHT_BG) >= (dark ? DARK_TARGET : LIGHT_TARGET)) {
    return hex;
  }

  let l = dark ? Math.max(l0, 0.55) : Math.min(l0, 0.5);
  const step = dark ? 0.02 : -0.02;
  for (let i = 0; i < 40; i += 1) {
    const c = fromHsl(h, s, Math.min(0.94, Math.max(0.12, l)));
    if (contrast(c, dark ? DARK_BG : LIGHT_BG) >= (dark ? DARK_TARGET : LIGHT_TARGET)) {
      return c;
    }
    l += step;
  }
  return fromHsl(h, s, dark ? 0.94 : 0.12);
}

function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

function luminance(hex: string): number {
  const rgb = parseHex(hex);
  if (!rgb) return 0;
  const c = rgb.map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}

/**
 * 一行的前/背景色。
 *
 * @returns 品牌色模式返回品牌色，否则返回 `null` 由调用方用分组色
 */
export function brandTint(distro: string, family: string, dark: boolean): string | null {
  const hex = brandOf(distro, family);
  if (!hex) return null;
  return readableBrand(hex, dark);
}

/** 有品牌字形的 slug 才有品牌色，避免"认得图标却给了个错色" */
export function hasBrandGlyph(distro: string, family: string): boolean {
  return brandOf(distro, family) !== "";
}

function parseHex(hex: string): [number, number, number] | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return null;
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function toHsl([r, g, b]: [number, number, number]): [number, number, number] {
  const R = r / 255;
  const G = g / 255;
  const B = b / 255;
  const max = Math.max(R, G, B);
  const min = Math.min(R, G, B);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  const h =
    max === R
      ? ((G - B) / d + (G < B ? 6 : 0)) / 6
      : max === G
        ? ((B - R) / d + 2) / 6
        : ((R - G) / d + 4) / 6;
  return [h, s, l];
}

function fromHsl(h: number, s: number, l: number): string {
  const f = (n: number) => {
    const k = (n + h * 12) % 12;
    const a = s * Math.min(l, 1 - l);
    return Math.round(255 * (l - a * Math.max(-1, Math.min(k - 3, Math.min(9 - k, 1)))));
  };
  return `#${[f(0), f(8), f(4)].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
}

/** 仅用于测试：slug 是否真的有字形 */
export function hasGlyph(slug: string): boolean {
  return Boolean(OS_GLYPHS[slug]);
}
