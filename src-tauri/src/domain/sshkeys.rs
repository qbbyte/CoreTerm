//! 应用托管的 SSH 密钥：生成、读取公钥、部署到远端 `authorized_keys`。
//!
//! 私钥只落在应用数据目录（`<app_dir>/keys`）里，界面只展示与复制公钥。
//! 部署复用已建立的 SSH 会话执行一条幂等命令，不额外建连接，也不碰密码认证。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, HashAlg, PrivateKey, PublicKey};
use serde::Serialize;

use crate::config::{app_dir, SSH_KEYS_DIR};
use crate::domain::ssh::{self, SshState};
use crate::error::{AppError, AppResult};

/// 部署公钥的超时：几条 shell 内建命令，正常几十毫秒。
const DEPLOY_TIMEOUT: Duration = Duration::from_secs(10);

/// 探测远端 shell 的超时：只 echo 两行，正常瞬间返回。
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// 远端默认 shell。Windows OpenSSH 默认跑 cmd，管理员配置过的可能是 PowerShell，
/// 三者的 `authorized_keys` 路径与幂等判断完全不同，必须先问清楚再下发。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RemoteShell {
    Posix,
    Cmd,
    PowerShell,
}

/// 探测命令：两种变量展开语法各 echo 一次，谁生效就知道是谁。
///
/// - cmd：`%COMSPEC%` 展开成 `...\cmd.exe`，第二行原样输出 `$env:COMSPEC`
/// - PowerShell：第一行原样输出 `%COMSPEC%`，第二行展开成 `...\cmd.exe`
/// - POSIX sh：两行都不展开（`$env` 为空时退化成 `:COMSPEC`）
const SHELL_PROBE_CMD: &str = "echo %COMSPEC%\necho $env:COMSPEC";

/// 解析探测输出。第一条输出行带 `.exe` 是 cmd，后续行才带的是 PowerShell，
/// 都没有就按 POSIX 处理（与旧行为一致，不会把普通 Linux 主机判错）。
fn detect_shell(probe: &str) -> RemoteShell {
    let lower = probe.to_lowercase();
    let mut lines = lower.lines();
    if lines.next().unwrap_or("").contains(".exe") {
        return RemoteShell::Cmd;
    }
    if lines.any(|l| l.contains(".exe")) {
        return RemoteShell::PowerShell;
    }
    RemoteShell::Posix
}

/// 生成部署命令。三种 shell 各自实现同一语义：建目录 → 建文件 → 已存在则跳过。
fn deploy_command(shell: RemoteShell, line: &str) -> String {
    match shell {
        RemoteShell::Posix => format!(
            "umask 077; \
             mkdir -p \"$HOME/.ssh\" && chmod 700 \"$HOME/.ssh\" && \
             touch \"$HOME/.ssh/authorized_keys\" && chmod 600 \"$HOME/.ssh/authorized_keys\" && \
             {{ grep -qxF '{line}' \"$HOME/.ssh/authorized_keys\" 2>/dev/null || \
             printf '%s\\n' '{line}' >> \"$HOME/.ssh/authorized_keys\"; }} && \
             echo CORETERM_KEY_OK"
        ),
        // cmd 不支持 && 组合重定向，逐行下发；findstr /x 做整行精确匹配
        RemoteShell::Cmd => format!(
            "if not exist \"%USERPROFILE%\\.ssh\" mkdir \"%USERPROFILE%\\.ssh\"\r\n\
             findstr /x /c:\"{line}\" \"%USERPROFILE%\\.ssh\\authorized_keys\" >nul 2>nul || \
             echo {line}>>\"%USERPROFILE%\\.ssh\\authorized_keys\"\r\n\
             echo CORETERM_KEY_OK"
        ),
        RemoteShell::PowerShell => format!(
            "$d = Join-Path $env:USERPROFILE '.ssh'; \
             New-Item -ItemType Directory -Force -Path $d | Out-Null; \
             $f = Join-Path $d 'authorized_keys'; \
             if (-not (Test-Path $f)) {{ New-Item -ItemType File -Force -Path $f | Out-Null }}; \
             $l = '{line}'; \
             if (-not (Select-String -Path $f -Pattern $l -SimpleMatch -Quiet)) {{ \
             Add-Content -Path $f -Value $l }}; \
             Write-Output CORETERM_KEY_OK"
        ),
    }
}

/// 公钥行的字符白名单：三种 shell 的引号与元字符规则不同，统一只放行
/// 算法名与 base64 里可能出现的字符，避免任何拼接注入。
fn safe_key_line(alg: &str, body: &str) -> AppResult<String> {
    let line = format!("{alg} {body}");
    let ok = line.chars().all(|c| {
        c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | '/' | '=' | '@' | ' ')
    });
    if ok {
        Ok(line)
    } else {
        Err("公钥里有非法字符（只允许算法名与 base64），已中止部署".into())
    }
}

/// 一把密钥在界面上的样子。只带公钥，私钥内容永远不出后端。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshKeyInfo {
    /// 文件名（如 `id_ed25519`）
    pub name: String,
    /// 私钥路径；用户选的是 `.pub` 时为去掉扩展名后的推定路径
    pub private_path: String,
    /// 公钥路径（`.pub`）
    pub public_path: String,
    /// OpenSSH 一行格式公钥（算法 + base64 + 注释）
    pub public_key: String,
    /// `SHA256:...` 指纹，用于和服务器 / 其它工具核对
    pub fingerprint: String,
    /// 是否在应用密钥目录里
    pub managed: bool,
}

fn key_dir() -> PathBuf {
    app_dir().join(SSH_KEYS_DIR)
}

/// 文件名白名单：只允许字母数字与 `-` `_` `.`，且不能是 `.` / `..`。
fn sanitize_name(raw: &str) -> AppResult<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Ok("id_ed25519".to_string());
    }
    let ok = name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(name.to_string())
    } else {
        Err("密钥名只能包含字母、数字与 - _ .".into())
    }
}

/// 列出应用密钥目录下的私钥。
pub fn list() -> AppResult<Vec<SshKeyInfo>> {
    let dir = key_dir();
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(&dir).map_err(|e| format!("读取密钥目录失败：{e}"))?;
    let mut out: Vec<SshKeyInfo> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file()
            || path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pub"))
        {
            continue;
        }
        // 目录里可能被用户放了别的东西：解析不了的直接跳过，不打断整页
        if let Ok(info) = inspect_path(&path) {
            out.push(info);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// 生成一把 ed25519 密钥并写入应用密钥目录，返回公钥信息。
pub fn generate(name: &str) -> AppResult<SshKeyInfo> {
    let name = sanitize_name(name)?;
    let dir = key_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建密钥目录失败：{e}"))?;
    let private_path = dir.join(&name);
    if private_path.exists() {
        return Err(format!("{} 已存在，换一个名字再生成", private_path.display()).into());
    }

    let key = PrivateKey::random(&mut rand::thread_rng(), Algorithm::Ed25519)
        .map_err(|e| format!("生成密钥失败：{e}"))?;
    let text = key
        .to_openssh(LineEnding::LF)
        .map_err(|e| format!("导出私钥失败：{e}"))?;
    write_private(&private_path, &text)?;

    let public_text = key
        .public_key()
        .to_openssh()
        .map_err(|e| format!("导出公钥失败：{e}"))?;
    let public_path = dir.join(format!("{name}.pub"));
    fs::write(&public_path, format!("{public_text}\n"))
        .map_err(|e| format!("写入公钥失败：{e}"))?;

    inspect_path(&private_path)
}

/// 读取任意一把密钥的公钥（用户在系统 `~/.ssh` 里已有的也能看）。
pub fn inspect(path: &str) -> AppResult<SshKeyInfo> {
    let path = path.trim();
    if path.is_empty() {
        return Err("请先选择私钥文件".into());
    }
    inspect_path(Path::new(path))
}

/// 删除应用密钥目录里的一把密钥（连同同名 `.pub`），返回剩余列表。
///
/// 只动托管目录：名字走白名单，外部路径既不能点名也拼不出来。
pub fn delete(name: &str) -> AppResult<Vec<SshKeyInfo>> {
    let name = sanitize_name(name)?;
    let dir = key_dir();
    let private_path = dir.join(&name);
    if !private_path.is_file() {
        return Err(format!("密钥 {name} 不存在").into());
    }
    fs::remove_file(&private_path).map_err(|e| format!("删除私钥失败：{e}"))?;
    // 公钥可能被用户手动删过，不存在不算失败
    let public_path = dir.join(format!("{name}.pub"));
    if public_path.is_file() {
        let _ = fs::remove_file(&public_path);
    }
    list()
}

/// 重命名应用密钥目录里的一把密钥（连同同名 `.pub`）。
///
/// 只改文件名、不搬目录：会话里存的是绝对路径，改名后需要用户自己重选路径。
pub fn rename(from: &str, to: &str) -> AppResult<Vec<SshKeyInfo>> {
    let from = sanitize_name(from)?;
    let to = sanitize_name(to)?;
    if from == to {
        return list();
    }
    let dir = key_dir();
    let src = dir.join(&from);
    if !src.is_file() {
        return Err(format!("密钥 {from} 不存在").into());
    }
    let dst = dir.join(&to);
    if dst.exists() {
        return Err(format!("{to} 已存在，换一个名字").into());
    }
    fs::rename(&src, &dst).map_err(|e| format!("重命名私钥失败：{e}"))?;
    let src_pub = dir.join(format!("{from}.pub"));
    if src_pub.is_file() {
        // 公钥改名失败不致命：读取时会退回去解析私钥
        let _ = fs::rename(&src_pub, dir.join(format!("{to}.pub")));
    }
    list()
}

fn inspect_path(path: &Path) -> AppResult<SshKeyInfo> {
    let is_pub = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pub"));
    // 选的是私钥时优先读同名 `.pub`：加密私钥不开口令也能拿到公钥
    let public_path = if is_pub {
        path.to_path_buf()
    } else {
        PathBuf::from(format!("{}.pub", path.display()))
    };
    let read_path = if is_pub || !public_path.is_file() {
        path
    } else {
        &public_path
    };
    let text = fs::read_to_string(read_path)
        .map_err(|e| format!("读取密钥失败（{}）：{e}", read_path.display()))?;
    let public = parse_public(&text)?;
    let public_key = public
        .to_openssh()
        .map_err(|e| format!("导出公钥失败：{e}"))?;
    let private_path = if is_pub {
        path.with_extension("")
    } else {
        path.to_path_buf()
    };

    Ok(SshKeyInfo {
        name: private_path
            .file_name()
            .map_or_else(|| "key".to_string(), |n| n.to_string_lossy().into_owned()),
        private_path: private_path.display().to_string(),
        public_path: public_path.display().to_string(),
        public_key,
        fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
        managed: private_path.starts_with(key_dir()),
    })
}

/// 公钥行或未加密私钥都能解析成公钥。
fn parse_public(text: &str) -> AppResult<PublicKey> {
    let trimmed = text.trim();
    if let Ok(key) = PublicKey::from_openssh(trimmed) {
        return Ok(key);
    }
    if let Ok(key) = PrivateKey::from_openssh(trimmed) {
        return Ok(key.public_key().clone());
    }
    Err("无法解析密钥：既不是 OpenSSH 公钥，也不是未加密的私钥".into())
}

/// 私钥落盘后收紧权限（Unix）；Windows 上应用目录本身就是当前用户私有。
fn write_private(path: &Path, text: &str) -> AppResult<()> {
    fs::write(path, text).map_err(|e| format!("写入私钥失败：{e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("设置私钥权限失败：{e}"))?;
    }
    Ok(())
}

/// 把公钥追加到远端 `~/.ssh/authorized_keys`（已存在则跳过）。
///
/// 先探测远端默认 shell：Linux / macOS 用 POSIX 写法（目录 700、文件 600），
/// Windows OpenSSH 默认 cmd、配置过的可能是 PowerShell，二者路径是
/// `%USERPROFILE%\.ssh\authorized_keys`。探测失败时退回 POSIX 写法，保持旧行为。
pub async fn deploy(state: &SshState, session_id: &str, key_path: &str) -> AppResult<String> {
    let info = inspect(key_path)?;
    let mut parts = info.public_key.split_whitespace();
    let alg = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("");
    if alg.is_empty() || body.is_empty() {
        return Err("公钥格式不正确，无法部署".into());
    }
    // 只比较算法与 base64：注释不同不该被当成另一把密钥重复追加
    let line = safe_key_line(alg, body)?;

    let probe = ssh::exec_collect(state, session_id, SHELL_PROBE_CMD, PROBE_TIMEOUT)
        .await
        .unwrap_or_default();
    let shell = detect_shell(&probe);
    let cmd = deploy_command(shell, &line);
    let out = ssh::exec_collect(state, session_id, &cmd, DEPLOY_TIMEOUT).await?;
    if out.contains("CORETERM_KEY_OK") {
        let path = if shell == RemoteShell::Posix {
            "~/.ssh/authorized_keys"
        } else {
            r"%USERPROFILE%\.ssh\authorized_keys"
        };
        Ok(format!("已写入远端 {path}（重复部署不会重复追加）"))
    } else {
        let detail = out.trim();
        Err(AppError::other(if detail.is_empty() {
            "远端没有返回结果，确认当前用户对 .ssh 目录有写权限".to_string()
        } else {
            format!("远端写入失败：{detail}")
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_name_strips_and_rejects_paths() {
        assert_eq!(sanitize_name("").expect("空名字有默认值"), "id_ed25519");
        assert_eq!(
            sanitize_name("  id_rsa ").expect("两侧空白应去掉"),
            "id_rsa"
        );
        assert!(sanitize_name("../id").is_err(), "不允许路径分隔符");
        assert!(sanitize_name("a/b").is_err());
        assert!(sanitize_name("..").is_err());
    }

    #[test]
    fn parse_public_accepts_openssh_line_and_plain_private_key() {
        let key =
            PrivateKey::random(&mut rand::thread_rng(), Algorithm::Ed25519).expect("生成密钥");
        let public = key.public_key().to_openssh().expect("导出公钥");

        let from_public = parse_public(&public).expect("公钥行应能解析");
        assert_eq!(from_public.to_openssh().expect("导出公钥"), public.trim());

        let private = key.to_openssh(LineEnding::LF).expect("导出私钥");
        assert!(parse_public(&private).is_ok(), "未加密私钥也要能取到公钥");
        assert!(parse_public("nonsense").is_err(), "乱写的内容应报错");
    }

    #[test]
    fn detects_remote_shell_from_probe_output() {
        // cmd：%COMSPEC% 在第一行展开，第二行原样输出
        assert_eq!(
            detect_shell("C:\\Windows\\system32\\cmd.exe\r\n$env:COMSPEC\r\n"),
            RemoteShell::Cmd
        );
        // PowerShell：第一行原样，第二行才展开
        assert_eq!(
            detect_shell("%COMSPEC%\r\nC:\\Windows\\system32\\cmd.exe\r\n"),
            RemoteShell::PowerShell
        );
        // POSIX：两行都不展开
        assert_eq!(
            detect_shell("%COMSPEC%\r\n:COMSPEC\r\n"),
            RemoteShell::Posix
        );
        // 探测失败（空输出）按 POSIX 处理，保持旧行为
        assert_eq!(detect_shell(""), RemoteShell::Posix);
    }

    #[test]
    fn deploy_command_targets_each_shell() {
        let line = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExample";
        let posix = deploy_command(RemoteShell::Posix, line);
        assert!(posix.contains("$HOME/.ssh/authorized_keys"));
        assert!(posix.contains("grep -qxF"));

        let cmd = deploy_command(RemoteShell::Cmd, line);
        assert!(cmd.contains(r"%USERPROFILE%\.ssh\authorized_keys"));
        assert!(cmd.contains("findstr /x"));
        assert!(cmd.contains("mkdir"));

        let ps = deploy_command(RemoteShell::PowerShell, line);
        assert!(ps.contains("Join-Path $env:USERPROFILE '.ssh'"));
        assert!(ps.contains("Select-String"));
        assert!(ps.contains("CORETERM_KEY_OK"));
    }

    #[test]
    fn key_line_rejects_shell_metacharacters() {
        assert!(safe_key_line("ssh-ed25519", "AAAA+/=").is_ok());
        // 证书算法名带 @ 也要放行
        assert!(safe_key_line("ssh-ed25519-cert-v01@openssh.com", "AAAA").is_ok());
        assert!(safe_key_line("ssh-ed25519", "AAA'&&rm -rf /").is_err());
        assert!(safe_key_line("ssh-ed25519", "AAA\";del x").is_err());
    }
}
