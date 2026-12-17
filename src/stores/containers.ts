/**
 * 进容器：把「进某个容器的交互会话」做成一条标签。
 *
 * 容器会话不复用宿主机标签的 id，也不重新连 SSH：它借宿主机会话的连接再开一条
 * 通道（Rust 侧 `docker_exec_open` → `ssh::open_exec_session`）。这样：
 *
 * - 不用再输一次密码 / 私钥口令，跳板机与 agent 转发也照旧；
 * - 关掉容器标签只关这一条通道，宿主机标签与它的 SFTP 不受影响；
 * - 容器里没有 SFTP、没有宿主机的监控数据，所以这类标签按「只有终端」处理。
 *
 * 不写 `sessions.json`：它没有地址与凭据，存下来换台机器也打不开。
 */

import type { SessionMeta } from "../types";
import { openSession } from "./session";
import { store } from "./state";

/**
 * 从容器页进某个容器。
 *
 * @param hostSessionId 宿主机会话的 sessionId（容器页读到的那个）
 * @param hostName 宿主机会话的名字，给标题栏区分「哪台机器上的容器」
 * @param container 容器名（Rust 侧还会再过滤一次字符）
 */
export function openContainerTab(
  hostSessionId: string,
  hostName: string,
  container: string
): SessionMeta | null {
  if (!hostSessionId) return null;
  // 同一个容器已经开着就直接切过去，不重复开通道
  const exist = store.containerSessions.find(
    (s) => s.containerName === container && s.containerHostId === hostSessionId
  );
  if (exist) {
    openSession(exist);
    return exist;
  }
  const meta: SessionMeta = {
    id: crypto.randomUUID(),
    name: container,
    group: "",
    host: "",
    port: 0,
    user: "",
    kind: "container",
    containerHostId: hostSessionId,
    containerName: container,
    containerHostName: hostName,
  };
  store.containerSessions.push(meta);
  openSession(meta);
  return meta;
}
