/**
 * 「临时标签保存为会话」时，给新建会话表单的预填值。
 *
 * 抽成纯函数便于单测：临时会话来自快速连接，可能没有端口 / 用户名 / 名称，
 * 这里统一兜底，弹窗只负责把结果塞进表单并补上代理、跳板等其余字段。
 */

export interface AdhocSource {
  name: string;
  host: string;
  port: number;
  user: string;
}

export interface AdhocSaveDefaults {
  name: string;
  group: string;
  host: string;
  port: number;
  user: string;
  savePassword: boolean;
  authType: "password";
  keyPath: string;
  autoLog: boolean;
  forwardAgent: boolean;
}

export function adhocSaveDefaults(
  meta: AdhocSource,
  hasCredential: boolean,
  autoLogDefault: boolean
): AdhocSaveDefaults {
  const user = meta.user.trim() || "root";
  const host = meta.host.trim();
  const port = meta.port > 0 ? meta.port : 22;
  return {
    name: meta.name.trim() || `${user}@${host}`,
    group: "",
    host,
    port,
    user,
    authType: "password",
    keyPath: "",
    // 只有凭据库里真的存过这台机器的密码才默认勾选，免得存出一个"记住空密码"的会话
    savePassword: hasCredential,
    autoLog: autoLogDefault,
    forwardAgent: false,
  };
}
