//! 容器：列 Docker 容器、看某个容器的日志尾巴。只读。
//!
//! 为什么不自己拼表格：`docker ps --format '{{json .}}'` 一行一个 JSON，端口映射
//! 里的逗号、镜像名里的斜杠都不用转义，解析也比按列切稳。
//!
//! 两个真实限制，如实返回：
//!
//! - **没装 docker / 没在跑** —— `available=false` 加原因，界面整块收起来，不显示空表。
//! - **不在 docker 组** —— 普通用户读 socket 会 `permission denied`，这是最常见的一种，
//!   单独说清楚（`sudo usermod -aG docker $USER` 后要重新登录）。
//!
//! 这一版**不提供**「进容器」：那要开一条跑 `docker exec -it sh` 的 PTY 会话，
//! 属于终端侧的改造，不是这一页能顺手加的。要看就 `docker exec -it <名字> sh`。

use serde::Serialize;
use serde_json::Value;

use crate::config::{CHECKUP_TIMEOUT, DOCKER_LOG_TIMEOUT};
use crate::domain::ssh::{exec_collect, SshState};
use crate::error::AppResult;

/// 最多列多少个：`docker ps -a` 在一些构建机上有几百个历史容器
const LIMIT: usize = 80;

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    /// 短 id（`docker ps` 默认给的就是 12 位）
    pub id: String,
    pub name: String,
    pub image: String,
    /// `running` / `exited` / `created` / `paused` …
    pub state: String,
    /// `Up 3 hours` / `Exited (0) 2 days ago`
    pub status: String,
    /// `0.0.0.0:8080->80/tcp`
    pub ports: String,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ContainerList {
    /// docker 可用（装了、在跑、有权限）
    pub available: bool,
    pub items: Vec<Container>,
    /// 不可用时的原因；可用时为空
    pub error: String,
}

const LIST_CMD: &str = "docker ps -a --format '{{json .}}' 2>&1 | head -n 200";

/// 列容器。
///
/// # Errors
///
/// 会话已断开、通道打不开，或超过 [`CHECKUP_TIMEOUT`] 没有收完。
pub(crate) async fn list(state: &SshState, id: &str) -> AppResult<ContainerList> {
    let text = exec_collect(state, id, LIST_CMD, CHECKUP_TIMEOUT).await?;
    Ok(parse_list(&text))
}

fn parse_list(text: &str) -> ContainerList {
    let lower = text.to_lowercase();
    if lower.contains("command not found") || lower.contains("executable file not found") {
        return unavailable("远端没有 docker");
    }
    if lower.contains("permission denied") {
        return unavailable(
            "当前账号没有 docker 权限（不在 docker 组）：sudo usermod -aG docker $USER 后重新登录",
        );
    }
    if lower.contains("cannot connect to the docker daemon") {
        return unavailable("docker 守护进程没在跑（systemctl status docker）");
    }

    let mut items: Vec<Container> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if !t.starts_with('{') {
            continue;
        }
        if let Some(c) = parse_one(t) {
            items.push(c);
        }
        if items.len() >= LIMIT {
            break;
        }
    }
    ContainerList {
        available: true,
        items,
        error: String::new(),
    }
}

/// 一个 JSON 对象 → 一条容器。缺字段就当空串，不整行丢掉 —— 用户看到 `—` 比看不到强。
fn parse_one(line: &str) -> Option<Container> {
    let v: Value = serde_json::from_str(line).ok()?;
    let get = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let name = get("Names");
    if name.is_empty() {
        return None;
    }
    Some(Container {
        id: get("ID"),
        name,
        image: get("Image"),
        state: get("State"),
        status: get("Status"),
        ports: get("Ports"),
    })
}

fn unavailable(reason: &str) -> ContainerList {
    ContainerList {
        available: false,
        items: Vec::new(),
        error: reason.to_string(),
    }
}

/// 一个容器的日志尾巴。stdout 与 stderr 合并（docker 自己也把它们分开给，
/// 但看日志的人不在乎哪条来自哪边）；超出上限就截断并标注。
///
/// # Errors
///
/// 会话已断开、通道打不开，或超过 [`DOCKER_LOG_TIMEOUT`] 没有收完。
pub(crate) async fn logs(
    state: &SshState,
    id: &str,
    container: &str,
    tail: u32,
) -> AppResult<String> {
    // 容器名只放行安全字符再拼命令：这条命令是拼出来的，不能给用户一个注入口
    let safe: String = container
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':' | '/'))
        .collect();
    if safe.is_empty() {
        return Err("容器名不合法".into());
    }
    let tail = tail.clamp(1, 2000);
    let cmd = format!("docker logs --tail {tail} {safe} 2>&1 | tail -c 32768");
    exec_collect(state, id, &cmd, DOCKER_LOG_TIMEOUT).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = concat!(
        r#"{"ID":"a1b2c3d4e5f6","Names":"web","Image":"nginx:1.27","State":"running","Status":"Up 3 hours","Ports":"0.0.0.0:8080->80/tcp"}"#,
        "\n",
        r#"{"ID":"ffffffffffff","Names":"db","Image":"postgres:16","State":"exited","Status":"Exited (0) 2 days ago","Ports":""}"#,
        "\n"
    );

    #[test]
    fn parses_json_lines() {
        let got = parse_list(TWO);
        assert!(got.available);
        assert_eq!(got.items.len(), 2);
        assert_eq!(got.items[0].name, "web");
        assert_eq!(got.items[0].ports, "0.0.0.0:8080->80/tcp");
        assert_eq!(got.items[1].state, "exited");
        assert!(got.items[1].ports.is_empty());
    }

    #[test]
    fn missing_docker_is_unavailable_not_empty() {
        let got = parse_list("sh: 1: docker: command not found\n");
        assert!(!got.available);
        assert!(got.error.contains("没有 docker"));
        assert!(got.items.is_empty());
    }

    #[test]
    fn permission_denied_explains_the_group_fix() {
        let got = parse_list(
            "permission denied while trying to connect to the Docker daemon socket at unix:///var/run/docker.sock\n",
        );
        assert!(!got.available);
        assert!(got.error.contains("docker 组"));
    }

    #[test]
    fn junk_lines_are_skipped_without_dropping_the_list() {
        let junk = format!("WARNING: something\n{TWO}not json\n");
        let got = parse_list(&junk);
        assert_eq!(got.items.len(), 2);
    }
}
