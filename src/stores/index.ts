/**
 * 状态层入口：`store.ts` 只做 `export * from "./stores"`，
 * 组件继续 `import { store, loadSessions } from "../store"`，无需改动。
 *
 * 分层：
 *   state.ts      数据形状（唯一单例）
 *   persist.ts    localStorage 读写
 *   ui.ts         主题 / 字体 / 登录脚本
 *   session.ts    会话列表与标签
 *   sessionlog.ts 自动会话日志
 *   workspace.ts  标签 / 分屏 / 所在页面的恢复与持久化
 *   sftp.ts       远端目录与上传下载
 *   forward.ts    端口转发（-L / -D）
 *   transfer.ts   传输进度事件
 *   transferQueue.ts 传输队列持久化 / 暂停 / 重试 / 恢复
 *   credential.ts 系统凭据库
 *   format.ts     数值格式化
 */

export { store } from "./state";
export type { TabConn, TabMeta } from "./state";

export * from "./ui";
export * from "./session";
export * from "./quick";
export * from "./sessionlog";
export * from "./workspace";
export * from "./groups";
export * from "./sftp";
export * from "./forward";
export * from "./broadcast";
export * from "./sysmon";
export * from "./logtail";
export * from "./ports";
export * from "./firewall";
export * from "./sudo";
export * from "./checkup";
export * from "./transfer";
export * from "./transferQueue";
export * from "./credential";
export * from "./format";
export * from "./history";
export * from "./worksets";
export * from "./cmdDict";
export * from "./batch";

export type {
  CheckItem,
  Checkup,
  ConnStatus,
  DiskStat,
  FirewallRule,
  FirewallStatus,
  ForwardKind,
  ForwardRule,
  HopConfig,
  LocalFileInfo,
  PortEntry,
  PortList,
  PortPolicy,
  ProcStat,
  ProxyConfig,
  RemoteEntry,
  SessionMeta,
  SysStats,
  TermFont,
  TermTheme,
  TransferTask,
} from "../types";
export * from "./docker";
export * from "./containers";
