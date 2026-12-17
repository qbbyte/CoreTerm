/**
 * 本次运行的 sudo 口令（内存，不落盘）。
 *
 * 只解决一件事：ufw 的状态与规则、`ss -p` 的进程名都要 root 才看得见，而让用户
 * 为了看一眼规则就去换个 root 账号重连，代价比这个功能本身还大。所以「网络」页
 * 允许用户临时填一次 sudo 口令，之后的轮询都用它跑同一段**只读**采集脚本。
 *
 * 明确不做的事，免得以后有人来"顺手加上"：
 *
 * - 不写 localStorage、不进系统凭据库、不随「会话包」导出；进程退出即失。
 * - 不用于任何写操作：这条通道只跑探测脚本，改规则仍然只能去面板或命令行。
 * - 换机器、断线、退出面板时按 sessionId 清掉，不留到别人的会话上。
 */

const passwords = new Map<string, string>();

/** 这台会话记过的口令；没有就返回 undefined（调用方据此走非提权路径）。 */
export function sudoOf(id: string): string | undefined {
  return id ? passwords.get(id) : undefined;
}

/** 记一条。空串等于清掉 —— 用户把输入框删空就是"别再用 sudo 了"。 */
export function setSudo(id: string, password: string) {
  if (!id) return;
  // 换行会把后续内容喂给 sh 当脚本，一律去掉
  const pw = password.replace(/[\r\n]/g, "");
  if (pw) passwords.set(id, pw);
  else passwords.delete(id);
}

/** 清一台会话的（不传 id = 全清）。 */
export function clearSudo(id?: string) {
  if (id === undefined) passwords.clear();
  else if (id) passwords.delete(id);
}
