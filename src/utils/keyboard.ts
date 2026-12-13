/**
 * 输入法组词时的回车是「选词」，不是「确认」。
 *
 * WebView2 / Chromium 在组词期间的 keydown 带 `isComposing`，部分输入法还会把
 * `keyCode` 记成 229。不能靠 keyup 判断：compositionend 往往先于 keyup 发生，
 * 那时 `isComposing` 已经回到 false，提交就会拿半截拼音去建分组、重命名或连接。
 * 所有「回车提交」统一走 keydown + 这个判断。
 */
export function isImeEnter(e: KeyboardEvent): boolean {
  return e.isComposing || e.keyCode === 229;
}
