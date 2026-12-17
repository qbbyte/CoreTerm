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
//! 这一版**提供**「进容器」，但只到「开一条跑 `docker exec -it <名字> <shell>` 的
//! PTY 通道」这一步：容器会话与宿主机会话共用同一条 SSH 连接（见
//! [`ssh::open_exec_session`]），不重新认证。容器内没有 SFTP —— 那边的
//! `sftp subsystem` 不存在，文件仍在宿主机上，要看文件就切回宿主机会话。
//!
//! 交互 shell 先探测再用：distroless / scratch 镜像里 `sh` / `bash` 都没有，
//! 直接把 docker 的报错糊到终端里既难懂又难查，所以先跑一次 `-c 'echo …'` 探路。

use serde::Serialize;
use serde_json::Value;

use crate::config::{CHECKUP_TIMEOUT, DOCKER_EXEC_TIMEOUT, DOCKER_LOG_TIMEOUT, TERM_TYPE};
use crate::domain::ssh::{self, exec_collect, SshState};
use crate::error::AppResult;
use crate::events::EventSink;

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

/// 进容器时依次尝试的交互 shell。两个都没有就让用户去命令行 ——
/// distroless / scratch 镜像本来就没有 shell，硬塞一个 `sh` 只会得到一句看不懂的报错。
const SHELLS: [&str; 2] = ["sh", "bash"];

/// 探测用的标记：出现在输出里就说明这个 shell 能起来
const SHELL_MARK: &str = "coreterm-shell-ok";

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ExecOpened {
    /// 新开的 PTY 会话 id（容器会话），与宿主机会话 id 不同
    pub session_id: String,
    /// 实际用上的 shell
    pub shell: String,
}

/// 容器名只放行安全字符再拼命令：这条命令是拼出来的，不能给用户一个注入口
fn safe_container(container: &str) -> AppResult<String> {
    let safe: String = container
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':' | '/'))
        .collect();
    if safe.is_empty() {
        return Err("容器名不合法".into());
    }
    Ok(safe)
}

/// 探测命令：不需要 PTY，跑通只回一行标记
fn probe_command(container: &str, shell: &str) -> String {
    format!("docker exec {container} {shell} -c 'echo {SHELL_MARK}' 2>&1")
}

/// 真正进容器的命令。`-i -t` 两件都要：没有 `-t` 交互 shell 不会有提示符与行编辑。
fn exec_command(container: &str, shell: &str) -> String {
    format!("docker exec -i -t -e TERM={TERM_TYPE} {container} {shell}")
}

/// 两个 shell 都起不来时，把 docker 的原始输出翻成一句能用的话。
fn exec_failure(output: &str) -> String {
    let lower = output.to_lowercase();
    if lower.contains("is not running") {
        return "容器没在运行：先 docker start（或 restart）再进".to_string();
    }
    if lower.contains("permission denied") {
        return "当前账号没有 docker 权限（不在 docker 组）：sudo usermod -aG docker $USER 后重新登录"
            .to_string();
    }
    if lower.contains("no such container") {
        return "容器已经不在了，刷新列表再看看".to_string();
    }
    if lower.contains("no such file") || lower.contains("executable file not found") {
        return "这个镜像里既没有 sh 也没有 bash（distroless / scratch 常见），没有可用的交互 shell"
            .to_string();
    }
    let last = output
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    if last.is_empty() {
        "进不去容器：docker exec 没有输出，原因未知".to_string()
    } else {
        format!("进不去容器：{last}")
    }
}

/// 挑一个能起来的 shell。
///
/// # Errors
///
/// 会话已断开、通道打不开，或两个 shell 都起不来（原因见 [`exec_failure`]）。
async fn pick_shell(state: &SshState, id: &str, container: &str) -> AppResult<&'static str> {
    let mut last = String::new();
    for shell in SHELLS {
        let out = exec_collect(
            state,
            id,
            &probe_command(container, shell),
            DOCKER_EXEC_TIMEOUT,
        )
        .await?;
        if out.contains(SHELL_MARK) {
            return Ok(shell);
        }
        last = out;
    }
    Err(exec_failure(&last).into())
}

/// 进容器：在宿主机会话的连接上开一条跑 `docker exec -it` 的 PTY 通道。
///
/// # Errors
///
/// 宿主机会话不存在、容器名不合法、没有可用 shell，或通道打不开。
pub(crate) async fn exec_open(
    sink: std::sync::Arc<dyn EventSink>,
    state: &SshState,
    host_id: &str,
    container: &str,
    cols: u32,
    rows: u32,
) -> AppResult<ExecOpened> {
    let safe = safe_container(container)?;
    let shell = pick_shell(state, host_id, &safe).await?;
    let session_id = ssh::open_exec_session(
        sink,
        state,
        host_id,
        &exec_command(&safe, shell),
        cols,
        rows,
    )
    .await?;
    Ok(ExecOpened {
        session_id,
        shell: shell.to_string(),
    })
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

    #[test]
    fn exec_command_carries_tty_term_and_safe_name() {
        let cmd = exec_command("web/api-1", "sh");
        assert_eq!(cmd, "docker exec -i -t -e TERM=xterm-256color web/api-1 sh");
        // 名字里的引号 / 分号 / 反引号一律被滤掉，拼不进命令
        let safe = safe_container("web;rm -rf /`id`").expect("滤完仍有字符");
        assert!(!safe.contains(';') && !safe.contains('`') && !safe.contains(' '));
        assert!(safe_container(";;;").is_err(), "滤完为空要直接拒绝");
    }

    #[test]
    fn exec_failure_names_the_real_reason() {
        assert!(
            exec_failure("Error response from daemon: Container abc is not running")
                .contains("没在运行")
        );
        assert!(exec_failure("permission denied while trying to connect").contains("docker 组"));
        assert!(exec_failure("Error: No such container: web").contains("不在了"));
        assert!(exec_failure(
            "OCI runtime exec failed: exec failed: exec: \"bash\": executable file not found"
        )
        .contains("既没有 sh 也没有 bash"));
        // 认不出的原因：原样带出最后一行，不吞掉信息
        assert!(exec_failure("something odd\n  boom  \n").contains("boom"));
        assert!(exec_failure("").contains("原因未知"));
    }
}
