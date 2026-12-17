/** 容器：列 Docker 容器、看某个容器的日志尾巴、进容器。 */

import { invoke } from "@tauri-apps/api/core";

import type { ContainerList } from "../types";

export const dockerList = (id: string) => invoke<ContainerList>("docker_list", { id });

export const dockerLogs = (id: string, container: string, tail = 200) =>
  invoke<string>("docker_logs", { id, container, tail });

/** 进容器：在 `hostId` 这条连接上开一条 PTY 通道，返回新会话 id 与实际用的 shell */
export const dockerExecOpen = (hostId: string, container: string, cols?: number, rows?: number) =>
  invoke<{ sessionId: string; shell: string }>("docker_exec_open", {
    hostId,
    container,
    cols,
    rows,
  });
