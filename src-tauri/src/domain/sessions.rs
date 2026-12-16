use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use super::ssh::forward::ForwardRule;
use super::ssh::ProxySpec;
use crate::config::{app_dir, SESSIONS_FILE};
use crate::error::{AppError, AppResult};

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub group: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// 是否把密码存进系统凭据库（默认不存）
    #[serde(default)]
    pub save_password: bool,
    /// 认证方式：password | key（旧配置缺省视为 password）
    #[serde(default = "default_auth")]
    pub auth_type: String,
    /// 私钥认证时的私钥文件路径
    #[serde(default)]
    pub key_path: String,
    /// 连接途径（SOCKS5 代理 / 跳板机）；`None` 与 `Direct` 等价。
    ///
    /// 跳板机密码与私钥口令属于凭据，写入前会被清空，只保留 `savePassword` 布尔。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<ProxySpec>,
    /// 连接建立后自动开启的转发规则；`id` 只是 `sessions.json` 里的稳定标识，
    /// 真正启动时后端会重新分配
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<ForwardRule>,
    /// 远端系统族。连上后探测一次写回，断开时列表也能显示对应系统图标。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    /// 远端系统的原始标识（`os-release` 的 `ID`，如 `rocky`），用于取品牌图标。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_distro: Option<String>,
    /// 远端系统全名（`Ubuntu 24.04.1 LTS`），用于悬浮提示。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_name: Option<String>,
    /// 终端字符集（WHATWG 标签，如 `utf-8` / `gbk` / `big5`）。
    ///
    /// 按会话存：连老系统时同一份字节要按 GBK / Big5 解，别的机器仍是 UTF-8。
    /// 缺省（`None`）就是 UTF-8，不认识的标签由前端退回 UTF-8，这里只做规整。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// 连上后是否自动把终端输出记到文件。
    ///
    /// `None` 表示跟随设置里的默认值 —— 不能做成 `bool`：那样老会话读出来一律是
    /// `false`，用户后来打开的全局默认对它们永远不生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_log: Option<bool>,
    /// 星标：主机库排序第一优先级。老数据没有这个字段，`None` 就是未标。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starred: Option<bool>,
    /// 连上后是否把本机 ssh-agent 转发给远端（等价 `ssh -A`）。
    /// `None` 等于不转发。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forward_agent: Option<bool>,
}

fn default_auth() -> String {
    "password".to_string()
}

fn file_path() -> PathBuf {
    app_dir().join(SESSIONS_FILE)
}

fn read_all() -> AppResult<Vec<SessionMeta>> {
    let path = file_path();
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("读取会话文件失败：{e}"))?;
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(&text).map_err(|e| AppError::other(format!("解析会话文件失败：{e}")))
}

fn write_all(list: &[SessionMeta]) -> AppResult<()> {
    let dir = app_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败：{e}"))?;
    let path = file_path();
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(list).map_err(|e| format!("序列化失败：{e}"))?;
    fs::write(&tmp, text).map_err(|e| format!("写入临时文件失败：{e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("替换会话文件失败：{e}"))?;
    Ok(())
}

/// 读取全部会话。
pub(crate) fn list() -> AppResult<Vec<SessionMeta>> {
    read_all()
}

/// 新增或更新（按 id 判定），返回写入后的完整列表。
pub(crate) fn upsert(meta: SessionMeta) -> AppResult<Vec<SessionMeta>> {
    let mut list = read_all()?;
    let mut meta = meta;
    meta.name = meta.name.trim().to_string();
    meta.host = meta.host.trim().to_string();
    meta.user = meta.user.trim().to_string();
    meta.group = meta.group.trim().to_string();
    // 字符集统一成小写标签；空串当作没设，别在文件里留个空字段
    meta.encoding = meta
        .encoding
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty());
    strip_secrets(&mut meta);

    if meta.name.is_empty() {
        return Err("会话名称不能为空".into());
    }
    if meta.host.is_empty() {
        return Err("主机地址不能为空".into());
    }
    if meta.user.is_empty() {
        return Err("用户名不能为空".into());
    }
    if meta.port == 0 {
        meta.port = 22;
    }

    if let Some(old) = list.iter_mut().find(|s| s.id == meta.id) {
        *old = meta;
    } else if list.iter().any(|s| s.name == meta.name) {
        return Err(format!("已存在同名会话：{}", meta.name).into());
    } else {
        list.push(meta);
    }
    write_all(&list)?;
    Ok(list)
}

/// 凭据不落盘：跳板机密码永远清空、私钥口令同理（与 `savePassword` 配合，
/// 密码本身只存在系统凭据库里）。顺带把 `Direct` 归一成 `None`，
/// 免得配置文件里多一层没有意义的 `{"kind":"direct"}`。
fn strip_secrets(meta: &mut SessionMeta) {
    if matches!(meta.proxy, Some(ProxySpec::Direct)) {
        meta.proxy = None;
        return;
    }
    if let Some(ProxySpec::Chain { hops }) = meta.proxy.as_mut() {
        for hop in hops {
            hop.password.clear();
            if hop.key_passphrase.as_deref().is_some_and(|p| !p.is_empty()) {
                hop.key_passphrase = None;
            }
        }
        return;
    }
    if let Some(ProxySpec::Jump {
        password,
        key_passphrase,
        ..
    }) = meta.proxy.as_mut()
    {
        password.clear();
        if key_passphrase.as_deref().is_some_and(|p| !p.is_empty()) {
            *key_passphrase = None;
        }
    }
}

/// 删除指定会话，返回剩余列表。
pub(crate) fn delete(id: &str) -> AppResult<Vec<SessionMeta>> {
    let mut list = read_all()?;
    list.retain(|s| s.id != id);
    write_all(&list)?;
    Ok(list)
}

/// 会话文件路径（纯字符串，供设置面板展示）。
pub(crate) fn file_path_string() -> String {
    file_path().display().to_string()
}
