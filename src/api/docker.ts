/** 容器：列 Docker 容器、看某个容器的日志尾巴。只读。 */

import { invoke } from "@tauri-apps/api/core";

import type { ContainerList } from "../types";

export const dockerList = (id: string) => invoke<ContainerList>("docker_list", { id });

export const dockerLogs = (id: string, container: string, tail = 200) =>
  invoke<string>("docker_logs", { id, container, tail });
