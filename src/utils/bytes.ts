/**
 * 字节与文本之间的转换小工具。
 *
 * 后端把终端输出、文件内容都以 base64 原样传原始字节，避免在 Rust 侧
 * 按字符串切分时切坏多字节字符；解码统一交给浏览器 TextDecoder。
 */

/** base64 → 原始字节 */
export function b64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/**
 * 按 WHATWG 标签建解码器（UTF-8 / GBK / Big5 / Shift_JIS …）。
 * 标签非法或内核不支持时退回 UTF-8，宁可乱码也不要整个预览挂掉。
 */
export function makeDecoder(encoding: string): TextDecoder {
  try {
    return new TextDecoder(encoding, { fatal: false });
  } catch {
    return new TextDecoder("utf-8", { fatal: false });
  }
}

/**
 * 人类可读的字节数（设置里展示日志目录占用用）：
 * 1023 → `1023 B`，1536 → `1.5 KB`，10 MB 以上取整，避免 `10.0 MB` 这种空小数。
 */
export function humanBytes(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  const text = i === 0 || v >= 10 ? String(Math.round(v)) : v.toFixed(1);
  return `${text} ${units[i]}`;
}
