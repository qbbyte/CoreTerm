//! SFTP 子系统：与终端复用同一条 SSH 连接（同一次认证、同一个 transport），
//! 只是在这条连接上再开一个 subsystem 通道。

use std::ffi::OsStr;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use encoding_rs::Encoding;
use russh::client::Handle;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::OpenFlags;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use super::ClientHandler;
use super::SshState;
use crate::config::{PREVIEW_CHUNK_BYTES, PREVIEW_SNIFF_BYTES, TRANSFER_CHUNK, TRANSFER_TICK};
use crate::error::{AppError, AppResult};
use crate::events::{EventSink, FailedFile, TransferProgress};

mod transfer_control;

pub(crate) use transfer_control::{cancel, set_limit, set_paused, set_task_limit};
use transfer_control::{checkpoint, finish, register, throttle, TransferControl, CANCELED_ERR};

/// 每个会话的 SFTP 通道状态，连接时即确定
#[derive(Clone)]
pub enum Slot {
    Ready {
        session: Arc<SftpSession>,
        cwd: String,
    },
    Failed {
        message: String,
    },
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SftpStatus {
    ready: bool,
    cwd: String,
    error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RemoteEntry {
    name: String,
    path: String,
    dir: bool,
    link: bool,
    size: u64,
    /// unix 秒；0 表示服务端没有返回修改时间
    mtime: u64,
    /// rwxr-xr-x 形式的权限串
    perm: String,
}

/// 上传前的同名冲突详情，供前端按文件选择覆盖 / 跳过 / 保留两者或只传较新文件。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ConflictInfo {
    name: String,
    local_path: String,
    local_dir: bool,
    local_size: u64,
    local_mtime: u64,
    remote_path: String,
    remote_dir: bool,
    remote_size: u64,
    remote_mtime: u64,
    /// 同名目录内部还会撞上的同名文件数（最多扫 [`MAX_CONFLICT_SCAN`] 个）
    nested_conflicts: u32,
    /// 其中本地 mtime 更新或大小不同的文件数
    nested_newer: u32,
    /// 目录内文件超过扫描上限，`nested_conflicts` 只是下限
    nested_limited: bool,
}

/// 上传 / 下载共用的传输选项。`skip_completed` 只在重试与恢复时开启；
/// `verify` 显式开启后每个文件提交完成会回读两侧做 SHA-256 比对。
#[derive(Clone, Copy, Debug, Default)]
// 每个开关对应冲突弹窗里独立的一组传输策略，保持平铺便于直接对照参数。
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct TransferOptions {
    pub skip_completed: bool,
    pub verify: bool,
    pub rename_conflicts: bool,
    /// 目录增量同步：远端已存在且不更旧的同名文件直接跳过
    pub sync_newer: bool,
}

/// 文本预览的一块。前端按 `next` 继续请求，直到 `eof`，因此能看完整文件。
///
/// 内容以原始字节的 base64 返回，由前端用 `TextDecoder(encoding, {stream:true})`
/// 流式解码 —— 这样跨块的 GBK 双字节、UTF-8 三字节字符都不会被切坏，
/// 后端也不必为每种编码各写一遍边界回溯。
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileChunk {
    path: String,
    name: String,
    /// 远端真实大小（字节）
    size: u64,
    /// 本块起点
    offset: u64,
    /// 本块实际返回的字节数
    read: u64,
    /// 下一块的起点；等于 size 表示读完
    next: u64,
    /// 已经读到文件末尾
    eof: bool,
    /// 是否判定为二进制（只在首块判定），此时 bytes 为空
    binary: bool,
    /// 内容所用编码的 WHATWG 标签（UTF-8 / GBK / Big5 / `Shift_JIS`…）
    encoding: String,
    /// 原始字节的 base64
    bytes: String,
}

fn perm_string(mode: Option<u32>, is_dir: bool) -> String {
    let Some(m) = mode else {
        return if is_dir { "drwxr-xr-x" } else { "-rw-r--r--" }.to_string();
    };
    let bits = m & 0o777;
    let mut s = String::with_capacity(10);
    s.push(if is_dir { 'd' } else { '-' });
    for (i, ch) in [('r', 0o400), ('w', 0o200), ('x', 0o100)]
        .iter()
        .enumerate()
    {
        let _ = i;
        s.push(if bits & ch.1 != 0 { ch.0 } else { '-' });
    }
    for ch in [('r', 0o40), ('w', 0o20), ('x', 0o10)] {
        s.push(if bits & ch.1 != 0 { ch.0 } else { '-' });
    }
    for ch in [('r', 0o4), ('w', 0o2), ('x', 0o1)] {
        s.push(if bits & ch.1 != 0 { ch.0 } else { '-' });
    }
    s
}

fn join_remote(dir: &str, name: &str) -> String {
    let d = dir.trim_end_matches('/');
    if d.is_empty() {
        format!("/{name}")
    } else {
        format!("{d}/{name}")
    }
}

fn base_name(p: &str) -> String {
    p.rsplit(['/', '\\'])
        .find(|s| !s.is_empty())
        .unwrap_or(p)
        .to_string()
}

fn session_of(state: &SshState, id: &str) -> AppResult<Arc<SftpSession>> {
    match state.slot_of(id) {
        Some(Slot::Ready { session, .. }) => Ok(session),
        Some(Slot::Failed { message }) => Err(message.into()),
        None => Err("SFTP 通道未打开".into()),
    }
}

// ---------------------------------------------------------------- 通道

/// 连接建立时调用：在同一条 SSH 连接上打开 sftp subsystem 通道。
pub(crate) async fn open(handle: &Handle<ClientHandler>) -> AppResult<(SftpSession, String)> {
    let chan = handle
        .channel_open_session()
        .await
        .map_err(|e| format!("打开 SFTP 通道失败：{e}"))?;

    chan.request_subsystem(true, "sftp")
        .await
        .map_err(|e| format!("申请 sftp 子系统失败（服务器可能未启用 SFTP）：{e}"))?;

    let sftp = SftpSession::new(chan.into_stream())
        .await
        .map_err(|e| format!("SFTP 握手失败：{e}"))?;

    let cwd = sftp
        .canonicalize(".")
        .await
        .map_err(|e| format!("获取远端主目录失败：{e}"))?
        .clone();

    Ok((sftp, cwd))
}

pub(crate) fn status(state: &SshState, id: &str) -> SftpStatus {
    match state.slot_of(id) {
        Some(Slot::Ready { cwd, .. }) => SftpStatus {
            ready: true,
            cwd,
            error: None,
        },
        Some(Slot::Failed { message }) => SftpStatus {
            ready: false,
            cwd: String::new(),
            error: Some(message),
        },
        None => SftpStatus {
            ready: false,
            cwd: String::new(),
            error: Some("会话未连接".into()),
        },
    }
}

pub(crate) async fn list(state: &SshState, id: &str, path: String) -> AppResult<Vec<RemoteEntry>> {
    let sftp = session_of(state, id)?;
    let target = if path.trim().is_empty() {
        ".".to_string()
    } else {
        path
    };

    let rd = sftp
        .read_dir(target.clone())
        .await
        .map_err(|e| format!("读取目录失败：{e}"))?;

    let mut out: Vec<RemoteEntry> = rd
        .filter_map(|e| {
            let name = e.file_name().clone();
            if name == "." || name == ".." {
                return None;
            }
            let meta = e.metadata();
            let ft = meta.file_type();
            let dir = ft.is_dir();
            Some(RemoteEntry {
                path: join_remote(&target, &name),
                name,
                dir,
                link: ft.is_symlink(),
                size: meta.size.unwrap_or(0),
                mtime: meta.mtime.map_or(0, u64::from),
                perm: perm_string(meta.permissions, dir),
            })
        })
        .collect();

    // 目录优先，再按名称不区分大小写
    out.sort_by(|a, b| {
        b.dir
            .cmp(&a.dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

pub(crate) async fn mkdir(state: &SshState, id: &str, path: String) -> AppResult<()> {
    let sftp = session_of(state, id)?;
    sftp.create_dir(path)
        .await
        .map_err(|e| AppError::other(format!("新建目录失败：{e}")))
}

pub(crate) async fn rename(state: &SshState, id: &str, from: String, to: String) -> AppResult<()> {
    let sftp = session_of(state, id)?;
    sftp.rename(from, to)
        .await
        .map_err(|e| AppError::other(format!("重命名失败：{e}")))
}

pub(crate) async fn remove(state: &SshState, id: &str, path: String, dir: bool) -> AppResult<()> {
    let sftp = session_of(state, id)?;
    if dir {
        sftp.remove_dir(path)
            .await
            .map_err(|e| AppError::other(format!("删除目录失败（非空目录不会递归删除）：{e}")))
    } else {
        sftp.remove_file(path)
            .await
            .map_err(|e| AppError::other(format!("删除文件失败：{e}")))
    }
}

// ---------------------------------------------------------------- 属性

/// 权限对话框要用的属性快照。
///
/// `mode` 只取低 12 位（含 setuid / setgid / sticky）：服务器给的原始值可能带着
/// 文件类型位（`0o100644`），直接回写会把类型位一起发过去。
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAttrs {
    path: String,
    mode: u32,
    uid: u32,
    gid: u32,
    /// 服务端愿意给的名字；没有就给空串，前端退回显示数字
    user: String,
    group: String,
    dir: bool,
}

/// 只允许 0o0000–0o7777，别的都是调用方算错了
fn checked_mode(mode: u32) -> AppResult<u32> {
    if mode & !0o7777 != 0 {
        return Err("权限位只能是 0–7777".into());
    }
    Ok(mode)
}

fn attrs_of(path: &str, meta: &russh_sftp::protocol::FileAttributes) -> RemoteAttrs {
    RemoteAttrs {
        path: path.to_string(),
        mode: meta.permissions.unwrap_or(0o644) & 0o7777,
        uid: meta.uid.unwrap_or(0),
        gid: meta.gid.unwrap_or(0),
        user: meta.user.clone().unwrap_or_default(),
        group: meta.group.clone().unwrap_or_default(),
        dir: meta.permissions.is_some_and(|m| m & 0o170_000 == 0o040_000),
    }
}

pub(crate) async fn attrs(state: &SshState, id: &str, path: String) -> AppResult<RemoteAttrs> {
    let sftp = session_of(state, id)?;
    let meta = sftp
        .symlink_metadata(&path)
        .await
        .map_err(|e| AppError::other(format!("读取属性失败：{e}")))?;
    Ok(attrs_of(&path, &meta))
}

/// 改权限 / 属主。`None` 表示这一项不动 —— 只改权限时不该顺手把属主也发一遍，
/// 有些服务端（以及非 root 用户）对「改属主」是直接拒绝的，连累整次修改失败。
pub(crate) async fn set_attrs(
    state: &SshState,
    id: &str,
    path: String,
    mode: Option<u32>,
    uid: Option<u32>,
    gid: Option<u32>,
) -> AppResult<RemoteAttrs> {
    let sftp = session_of(state, id)?;
    let mode = mode.map(checked_mode).transpose()?;
    if mode.is_none() && uid.is_none() && gid.is_none() {
        return Err("没有要修改的项".into());
    }
    let want = russh_sftp::protocol::FileAttributes {
        size: None,
        uid,
        user: None,
        gid,
        group: None,
        permissions: mode,
        atime: None,
        mtime: None,
    };
    sftp.set_metadata(&path, want).await.map_err(|e| {
        AppError::other(format!("修改属性失败：{e}（改属主通常需要 root 或 sudo）"))
    })?;
    let meta = sftp
        .symlink_metadata(&path)
        .await
        .map_err(|e| AppError::other(format!("修改后回读属性失败：{e}")))?;
    Ok(attrs_of(&path, &meta))
}

// ---------------------------------------------------------------- 外部编辑器

/// 编辑器场景的大小上限：都是些配置文件，真超过这个尺寸就该走下载而不是编辑。
const EDIT_MAX_BYTES: u64 = 8 * 1024 * 1024;

fn edit_root() -> PathBuf {
    std::env::temp_dir().join("coreterm-edit")
}

/// 把远端文件落到本地临时目录，返回本地绝对路径，交给系统默认程序打开。
///
/// 每个文件一个独立子目录：同时编辑两个同名的 `nginx.conf` 不会互相覆盖。
pub(crate) async fn fetch_for_edit(
    state: &SshState,
    id: &str,
    remote_path: String,
) -> AppResult<String> {
    let sftp = session_of(state, id)?;
    let meta = sftp
        .metadata(remote_path.clone())
        .await
        .map_err(|e| format!("读取 {remote_path} 信息失败：{e}"))?;
    let size = meta.size.unwrap_or(0);
    if size > EDIT_MAX_BYTES {
        return Err(format!(
            "文件 {size} 字节，超过编辑器上限 {} MB，请直接下载",
            EDIT_MAX_BYTES / 1024 / 1024
        )
        .into());
    }

    let mut file = sftp
        .open(remote_path.clone())
        .await
        .map_err(|e| format!("打开 {remote_path} 失败：{e}"))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)
        .await
        .map_err(|e| format!("读取 {remote_path} 失败：{e}"))?;

    let dir = edit_root().join(uuid::Uuid::new_v4().to_string());
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("创建临时目录失败：{e}"))?;
    let local = dir.join(base_name(&remote_path));
    tokio::fs::write(&local, &buf)
        .await
        .map_err(|e| format!("写入临时文件失败：{e}"))?;
    Ok(local.display().to_string())
}

/// 本地改完回传：与普通上传一样走临时文件 + 原子替换，写到一半断线不会毁掉远端文件。
pub(crate) async fn push_from_edit(
    state: &SshState,
    id: &str,
    remote_path: String,
    local_path: String,
) -> AppResult<()> {
    let bytes = tokio::fs::read(&local_path)
        .await
        .map_err(|e| format!("读取 {local_path} 失败：{e}"))?;
    if bytes.len() as u64 > EDIT_MAX_BYTES {
        return Err("文件过大，请改走上传".into());
    }

    let sftp = session_of(state, id)?;
    let part = remote_part(&remote_path);
    let mut dst = sftp
        .create(part.as_str())
        .await
        .map_err(|e| format!("创建远端临时文件失败：{e}"))?;
    dst.write_all(&bytes)
        .await
        .map_err(|e| format!("写入远端失败：{e}"))?;
    dst.shutdown()
        .await
        .map_err(|e| format!("关闭远端文件失败：{e}"))?;
    commit_remote(&sftp, &part, &remote_path).await
}

// ---------------------------------------------------------------- 预览

/// 粗略判定二进制：含 NUL，或控制字符占比过高。
///
/// 只用于首块，命中就整份文件不渲染文本 —— 把真正的二进制当文本画出来
/// 会直接糊满一屏乱码，比提示「看不了」更糟。
fn looks_binary(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(PREVIEW_SNIFF_BYTES)];
    if head.is_empty() {
        return false;
    }
    if head.contains(&0) {
        return true;
    }
    let ctrl = head
        .iter()
        .filter(|&&b| b < 0x09 || (0x0e..0x20).contains(&b) || b == 0x7f)
        .count();
    ctrl * 100 / head.len() > 10
}

/// 判断内容编码：BOM 优先，其次合法 UTF-8，最后交给 chardetng 统计探测。
///
/// 纯 ASCII 也是合法 UTF-8，会走第二条分支直接判定 UTF-8，
/// 不会被探测器猜成 windows-1252 之类。
fn detect_encoding(head: &[u8]) -> &'static Encoding {
    if let Some((enc, _)) = Encoding::for_bom(head) {
        return enc;
    }
    if std::str::from_utf8(head).is_ok() {
        return encoding_rs::UTF_8;
    }
    let mut detector = chardetng::EncodingDetector::new();
    detector.feed(head, true);
    detector.guess(None, true)
}

/// 读取远端文本文件的一块。`offset` 为字节偏移，首块传 0；
/// `encoding` 首块传 `None`，之后把上次返回的标签带回来，
/// 保证整份文件始终用同一套编码解码。
pub(crate) async fn read_chunk(
    state: &SshState,
    id: &str,
    path: String,
    offset: u64,
    encoding: Option<String>,
) -> AppResult<FileChunk> {
    let sftp = session_of(state, id)?;

    let meta = sftp
        .metadata(path.as_str())
        .await
        .map_err(|e| format!("读取文件属性失败：{e}"))?;
    if meta.file_type().is_dir() {
        return Err("这是一个目录，无法查看内容".into());
    }
    let size = meta.size.unwrap_or(0);
    let name = base_name(&path);

    // 文件在阅读期间被截短：别再越界要数据
    if offset > 0 && size > 0 && offset >= size {
        return Ok(FileChunk {
            name,
            path,
            size,
            offset,
            read: 0,
            next: size,
            eof: true,
            binary: false,
            encoding: encoding.unwrap_or_else(|| "UTF-8".into()),
            bytes: String::new(),
        });
    }

    let mut file = sftp
        .open(path.as_str())
        .await
        .map_err(|e| format!("打开文件失败：{e}"))?;
    if offset > 0 {
        file.seek(SeekFrom::Start(offset))
            .await
            .map_err(|e| format!("定位文件失败：{e}"))?;
    }

    // 不按 size 预分配：有的服务器 stat 返回 0，实际文件很大
    let mut buf: Vec<u8> = Vec::with_capacity(PREVIEW_CHUNK_BYTES.min(64 * 1024));
    let mut chunk = vec![0u8; TRANSFER_CHUNK.min(PREVIEW_CHUNK_BYTES)];
    while buf.len() < PREVIEW_CHUNK_BYTES {
        let want = (PREVIEW_CHUNK_BYTES - buf.len()).min(chunk.len());
        let n = file
            .read(&mut chunk[..want])
            .await
            .map_err(|e| format!("读取文件失败：{e}"))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    // File 的 Drop 里已经 close_nowait，这里 drop 即释放远端句柄
    drop(file);

    // 只有首块做二进制嗅探，后续块不必重复判断
    if offset == 0 && looks_binary(&buf) {
        return Ok(FileChunk {
            name,
            path,
            size,
            offset,
            read: buf.len() as u64,
            next: offset,
            eof: true,
            binary: true,
            encoding: "UTF-8".into(),
            bytes: String::new(),
        });
    }

    let short = buf.len() < PREVIEW_CHUNK_BYTES;
    // 首块探测编码；后续块沿用客户端带回来的标签，避免整份文件混用两套解码
    let enc = if offset == 0 {
        detect_encoding(&buf)
    } else {
        encoding
            .as_deref()
            .and_then(|label| Encoding::for_label(label.as_bytes()))
            .unwrap_or(encoding_rs::UTF_8)
    };

    let read = buf.len() as u64;
    let next = offset + read;
    Ok(FileChunk {
        name,
        path,
        size,
        offset,
        read,
        next,
        // size 为 0 表示服务端没给大小，此时只能靠「读不满一块」判断到底
        eof: short || (size > 0 && next >= size),
        binary: false,
        encoding: enc.name().to_string(),
        bytes: B64.encode(&buf),
    })
}

// ---------------------------------------------------------------- 目录树

/// 单次目录传输的文件数上限。误把 `node_modules` 拖进来时及时止损，
/// 而不是等半小时才发现传了几万个无关文件。
const MAX_TREE_FILES: usize = 20_000;

/// 相对根目录的一个文件。
struct TreeItem {
    /// 相对路径，统一用 `/` 分隔，接远端路径时直接拼
    rel: String,
    /// 源路径：上传是本地绝对路径，下载是远端绝对路径
    src: String,
    /// 文件大小；断点续传时用来判断残留的临时文件还能不能接
    size: u64,
    /// unix 权限位与修改时间（unix 秒），用于传输后还原属性
    mode: Option<u32>,
    mtime: Option<u32>,
}

#[derive(Default)]
struct Tree {
    files: Vec<TreeItem>,
    /// 子目录的相对路径；空目录靠它保留结构
    dirs: Vec<String>,
    total: u64,
}

fn tree_limit() -> AppError {
    format!("目录内文件超过 {MAX_TREE_FILES} 个，已中止（可先打包成压缩包再传）").into()
}

fn child_rel(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

/// 遍历本地目录。符号链接一律跳过：既避免环，也避免把链接目标当普通文件多复制一份。
fn walk_local(root: &Path) -> AppResult<Tree> {
    let mut tree = Tree::default();
    let mut stack = vec![(root.to_path_buf(), String::new())];

    while let Some((abs, rel)) = stack.pop() {
        let rd = std::fs::read_dir(&abs)
            .map_err(|e| format!("读取本地目录 {} 失败：{e}", abs.display()))?;
        for ent in rd {
            let ent = ent.map_err(|e| format!("读取本地目录 {} 失败：{e}", abs.display()))?;
            let ft = ent
                .file_type()
                .map_err(|e| format!("读取 {} 的类型失败：{e}", ent.path().display()))?;
            if ft.is_symlink() {
                continue;
            }
            let child = child_rel(&rel, &ent.file_name().to_string_lossy());
            if ft.is_dir() {
                tree.dirs.push(child.clone());
                stack.push((ent.path(), child));
            } else if ft.is_file() {
                let meta = ent.metadata().ok();
                let size = meta.as_ref().map_or(0, std::fs::Metadata::len);
                let (mode, mtime) = meta.as_ref().map_or((None, None), local_attrs);
                tree.total += size;
                tree.files.push(TreeItem {
                    rel: child,
                    src: ent.path().display().to_string(),
                    size,
                    mode,
                    mtime,
                });
                if tree.files.len() > MAX_TREE_FILES {
                    return Err(tree_limit());
                }
            }
        }
    }

    Ok(tree)
}

/// 遍历远端目录。用显式栈而不是递归 —— async 递归要 `Box::pin`，这里没必要。
async fn walk_remote(sftp: &SftpSession, root: &str) -> AppResult<Tree> {
    let mut tree = Tree::default();
    let mut stack = vec![(root.to_string(), String::new())];

    while let Some((abs, rel)) = stack.pop() {
        let rd = sftp
            .read_dir(abs.clone())
            .await
            .map_err(|e| format!("读取远端目录 {abs} 失败：{e}"))?;
        for e in rd {
            let name = e.file_name().clone();
            if name == "." || name == ".." {
                continue;
            }
            let meta = e.metadata();
            let ft = meta.file_type();
            if ft.is_symlink() {
                continue;
            }
            let child = child_rel(&rel, &name);
            let child_abs = join_remote(&abs, &name);
            if ft.is_dir() {
                tree.dirs.push(child.clone());
                stack.push((child_abs, child));
            } else {
                let size = meta.size.unwrap_or(0);
                tree.total += size;
                tree.files.push(TreeItem {
                    rel: child,
                    src: child_abs,
                    size,
                    mode: meta.permissions.map(|m| m & 0o7777),
                    mtime: meta.mtime,
                });
                if tree.files.len() > MAX_TREE_FILES {
                    return Err(tree_limit());
                }
            }
        }
    }

    Ok(tree)
}

/// 读本地文件的权限位与修改时间（unix 秒），失败时对应项为 None。
fn local_attrs(meta: &std::fs::Metadata) -> (Option<u32>, Option<u32>) {
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        Some(meta.permissions().mode() & 0o7777)
    };
    #[cfg(not(unix))]
    let mode = None;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX));
    (mode, mtime)
}

/// 传输完成后把来源文件的权限 / mtime 尽量写回目标；服务端拒绝不影响传输结果。
async fn apply_remote_attrs(
    sftp: &SftpSession,
    target: &str,
    mode: Option<u32>,
    mtime: Option<u32>,
) {
    if mode.is_none() && mtime.is_none() {
        return;
    }
    let want = russh_sftp::protocol::FileAttributes {
        size: None,
        uid: None,
        user: None,
        gid: None,
        group: None,
        permissions: mode,
        atime: None,
        mtime,
    };
    let _ = sftp.set_metadata(target, want).await;
}

/// 下载完成后还原本地文件的权限 / mtime；失败忽略，不把成功传输判成失败。
fn apply_local_attrs(target: &Path, mode: Option<u32>, mtime: Option<u32>) {
    if let Some(ts) = mtime {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(target) {
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(u64::from(ts));
            let _ = file.set_times(std::fs::FileTimes::new().set_modified(time));
        }
    }
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(target, std::fs::Permissions::from_mode(m));
    }
    #[cfg(not(unix))]
    let _ = mode;
}

/// 建远端目录，已存在直接跳过 —— 整目录重传时不该因为根目录还在就失败。
async fn ensure_dir(sftp: &SftpSession, path: &str) -> AppResult<()> {
    if matches!(sftp.try_exists(path).await, Ok(true)) {
        return Ok(());
    }
    sftp.create_dir(path.to_string())
        .await
        .map_err(|e| format!("创建远端目录 {path} 失败：{e}"))?;
    Ok(())
}

// ---------------------------------------------------------------- 传输

/// 未完成传输的临时文件后缀。
///
/// 上传写在远端目标文件同目录、下载写在本地同目录 —— 只有同卷一才能用
/// `rename` 原子替换，跨卷会退化成"复制 + 删除"，中途失败仍然只有半份文件。
const PART_SUFFIX: &str = ".coreterm-part";

fn remote_part(path: &str) -> String {
    format!("{path}{PART_SUFFIX}")
}

fn local_part(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(OsStr::to_os_string)
        .unwrap_or_default();
    name.push(PART_SUFFIX);
    path.with_file_name(name)
}

/// 上传的续传起点：临时文件存在且不超过总大小，就从它末尾接着写。
/// 超过总大小说明本地文件变小过（或换了文件），残留没有意义，删掉重来。
async fn remote_resume_offset(sftp: &SftpSession, part: &str, total: u64) -> u64 {
    let Ok(meta) = sftp.metadata(part).await else {
        return 0;
    };
    let size = meta.size.unwrap_or(0);
    if size > total {
        let _ = sftp.remove_file(part).await;
        return 0;
    }
    size
}

/// 下载的续传起点，规则与上传对称。
fn local_resume_offset(part: &Path, total: u64) -> u64 {
    let Ok(meta) = std::fs::metadata(part) else {
        return 0;
    };
    if meta.len() > total {
        std::fs::remove_file(part).ok();
        return 0;
    }
    meta.len()
}

/// 目录重试 / 恢复时的跳过判断（上传侧）：目标已经完整落盘且没有未完成的临时文件。
///
/// 只看目标大小不看 `.part` 是不够的：上次覆盖上传可能留下了旧版本的同名同大小文件，
/// 此时 `.part` 还在，必须继续续传并原子替换，不能当作已完成跳过。
async fn remote_file_complete(sftp: &SftpSession, target: &str, part: &str, size: u64) -> bool {
    let Ok(meta) = sftp.metadata(target).await else {
        return false;
    };
    if meta.size != Some(size) {
        return false;
    }
    matches!(sftp.try_exists(part).await, Ok(false))
}

/// 目录重试 / 恢复时的跳过判断（下载侧），规则与上传对称。
fn local_file_complete(target: &Path, part: &Path, size: u64) -> bool {
    if part.exists() {
        return false;
    }
    std::fs::metadata(target).is_ok_and(|m| m.len() == size)
}

/// 临时文件替换目标。
///
/// 优先 `posix-rename@openssh.com`：一条请求里原子覆盖。服务端不支持时
/// （返回 `Ok(false)`）退回"先删后改名"—— 有极短的窗口期，但比直接往目标
/// 文件里截断写入安全得多：失败时目标文件仍是上一版完整内容。
async fn commit_remote(sftp: &SftpSession, part: &str, target: &str) -> AppResult<()> {
    match sftp.posix_rename(part, target).await {
        Ok(true) => return Ok(()),
        Ok(false) => {}
        Err(e) => return Err(format!("替换远端文件失败：{e}").into()),
    }
    if sftp.try_exists(target).await.unwrap_or(false) {
        sftp.remove_file(target)
            .await
            .map_err(|e| format!("删除旧的远端文件失败：{e}"))?;
    }
    sftp.rename(part, target)
        .await
        .map_err(|e| format!("重命名临时文件失败：{e}"))?;
    Ok(())
}

/// 本地收尾：先删同名目标再改名，避免 Windows 上 `rename` 遇到已存在文件。
fn commit_local(part: &Path, target: &Path) -> AppResult<()> {
    if target.exists() {
        std::fs::remove_file(target).map_err(|e| format!("替换本地文件失败：{e}"))?;
    }
    std::fs::rename(part, target).map_err(|e| format!("重命名临时文件失败：{e}").into())
}

fn unix_secs(t: std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

const MAX_CONFLICT_SCAN: usize = 1000;

/// 同名目录内部再扫一层：统计内部同名文件数与较新文件数，给冲突弹窗提示。
/// 最多检查 [`MAX_CONFLICT_SCAN`] 个文件，避免点一下大目录先卡在探测上。
async fn nested_conflict_summary(
    sftp: &SftpSession,
    local_dir: &str,
    remote_dir: &str,
) -> (u32, u32, bool) {
    let root = PathBuf::from(local_dir);
    let Ok(Ok(tree)) = tokio::task::spawn_blocking(move || walk_local(&root)).await else {
        return (0, 0, false);
    };
    let limited = tree.files.len() > MAX_CONFLICT_SCAN;
    let mut conflicts = 0u32;
    let mut newer = 0u32;
    for f in tree.files.iter().take(MAX_CONFLICT_SCAN) {
        let remote = join_remote(remote_dir, &f.rel);
        let Ok(meta) = sftp.metadata(remote.as_str()).await else {
            continue;
        };
        if meta.file_type().is_dir() {
            continue;
        }
        conflicts = conflicts.saturating_add(1);
        if local_is_newer(
            f.size,
            f.mtime,
            meta.size.unwrap_or(0),
            meta.mtime.unwrap_or(0),
        ) {
            newer = newer.saturating_add(1);
        }
    }
    (conflicts, newer, limited)
}

/// 远端是否已存在且不旧于本地同名文件：仅同步较新 / 增量合并时跳过。
/// 两边都能拿到 mtime 时严格比较时间（同秒再比大小）；缺时间时退化为大小一致即跳过。
fn local_is_newer(
    local_size: u64,
    local_mtime: Option<u32>,
    remote_size: u64,
    remote_mtime: u32,
) -> bool {
    let ltime = u64::from(local_mtime.unwrap_or(0));
    let rtime = u64::from(remote_mtime);
    if ltime > 0 && rtime > 0 {
        if ltime == rtime {
            return local_size != remote_size;
        }
        return ltime > rtime;
    }
    local_size != remote_size
}

/// 远端路径存在且内容不比本地新时应跳过。目录 / 类型不一致不跳过，交给后续覆盖或报错。
async fn remote_not_newer(
    sftp: &SftpSession,
    remote: &str,
    local_size: u64,
    local_mtime: Option<u32>,
) -> bool {
    let Ok(meta) = sftp.metadata(remote).await else {
        return false;
    };
    if meta.file_type().is_dir() {
        return false;
    }
    !local_is_newer(
        local_size,
        local_mtime,
        meta.size.unwrap_or(0),
        meta.mtime.unwrap_or(0),
    )
}

/// 上传前探测远端是否已有同名条目，返回双方大小与修改时间，避免静默覆盖。
pub(crate) async fn check_conflict(
    state: &SshState,
    id: &str,
    local_paths: Vec<String>,
    remote_dir: String,
) -> AppResult<Vec<ConflictInfo>> {
    let sftp = session_of(state, id)?;
    let mut hit = Vec::new();
    for local in local_paths {
        let name = base_name(&local);
        let remote = join_remote(&remote_dir, &name);
        let Ok(remote_meta) = sftp.metadata(remote.as_str()).await else {
            continue;
        };
        let local_meta = tokio::fs::metadata(&local).await.ok();
        let local_dir = local_meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let remote_dir = remote_meta.file_type().is_dir();
        let local_mtime = local_meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .map_or(0, unix_secs);
        let (nested_conflicts, nested_newer, nested_limited) = if local_dir && remote_dir {
            nested_conflict_summary(&sftp, &local, &remote).await
        } else {
            (0, 0, false)
        };
        hit.push(ConflictInfo {
            name,
            local_path: local,
            local_dir,
            local_size: local_meta.as_ref().map_or(0, std::fs::Metadata::len),
            local_mtime,
            remote_path: remote,
            remote_dir,
            remote_size: remote_meta.size.unwrap_or(0),
            remote_mtime: u64::from(remote_meta.mtime.unwrap_or(0)),
            nested_conflicts,
            nested_newer,
            nested_limited,
        });
    }
    Ok(hit)
}

/// 单个文件读完算 SHA-256；上传与下载校验共用，避免两侧实现不一致。
async fn sha256_reader<R: tokio::io::AsyncRead + Unpin>(mut reader: R) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; TRANSFER_CHUNK];
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

async fn hash_local(path: &Path) -> AppResult<String> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|e| format!("校验时打开本地文件失败：{e}"))?;
    sha256_reader(file)
        .await
        .map_err(|e| format!("校验时读取本地文件失败：{e}").into())
}

async fn hash_remote(sftp: &SftpSession, path: &str) -> AppResult<String> {
    let file = sftp
        .open(path)
        .await
        .map_err(|e| format!("校验时打开远端文件失败：{e}"))?;
    sha256_reader(file)
        .await
        .map_err(|e| format!("校验时读取远端文件失败：{e}").into())
}

/// 比对本地与远端文件内容；不一致直接报错，让该文件进入失败清单或整任务失败。
async fn verify_local_remote(sftp: &SftpSession, local: &Path, remote: &str) -> AppResult<()> {
    let (l, r) = tokio::try_join!(hash_local(local), hash_remote(sftp, remote))?;
    if l != r {
        return Err(format!("SHA-256 校验不一致：{remote}").into());
    }
    Ok(())
}

fn numbered_name(name: &str, n: u32) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

/// 「保留两者」时在目标目录里找第一个不存在的编号名：`a.txt` → `a (1).txt`。
async fn unique_remote_name(sftp: &SftpSession, dir: &str, name: &str) -> String {
    for n in 1..=9999 {
        let candidate = numbered_name(name, n);
        let path = join_remote(dir, &candidate);
        if !matches!(sftp.try_exists(path.as_str()).await, Ok(true)) {
            return candidate;
        }
    }
    format!("{}-{}", uuid::Uuid::new_v4(), name)
}

/// 收尾：成功按 `size` 补满（有的服务端报的大小偏小），失败保留最后发出去的进度。
fn report(sink: &Arc<dyn EventSink>, prog: TransferProgress, result: &AppResult<()>) {
    match result {
        Ok(()) => sink.transfer(TransferProgress {
            transferred: prog.size,
            done_files: prog.files,
            status: "done".into(),
            ..prog
        }),
        Err(e) if e.to_string() == CANCELED_ERR => sink.transfer(TransferProgress {
            status: "cancelled".into(),
            error: None,
            ..prog
        }),
        Err(e) => sink.transfer(TransferProgress {
            status: "failed".into(),
            error: Some(e.to_string()),
            ..prog
        }),
    }
}

/// 还没走到进度条就失败（遍历目录出错之类），也得让抽屉里出现一条红色任务。
fn emit_fail(
    sink: &Arc<dyn EventSink>,
    tid: &str,
    name: &str,
    dir: &str,
    target: &str,
    error: &AppError,
) {
    sink.transfer(TransferProgress {
        tid: tid.to_string(),
        name: name.to_string(),
        dir: dir.to_string(),
        target: target.to_string(),
        size: 0,
        transferred: 0,
        files: 0,
        done_files: 0,
        status: "failed".into(),
        error: Some(error.to_string()),
        failed_files: Vec::new(),
    });
}

fn progress_of(
    tid: &str,
    name: &str,
    dir: &str,
    target: String,
    size: u64,
    files: u32,
) -> TransferProgress {
    TransferProgress {
        tid: tid.to_string(),
        name: name.to_string(),
        dir: dir.to_string(),
        target,
        size,
        transferred: 0,
        files,
        done_files: 0,
        status: "running".into(),
        error: None,
        failed_files: Vec::new(),
    }
}

fn file_count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// 上传本地文件或整个目录到远端目录。
///
/// 每个顶层条目对应一个任务：文件是一条进度条，目录是整棵树传完才算一条 ——
/// 否则几百个文件会瞬间刷满抽屉，反而看不出整体的进度。
pub(crate) fn upload(
    sink: Arc<dyn EventSink>,
    state: &SshState,
    id: &str,
    local_paths: Vec<String>,
    remote_dir: String,
    opts: TransferOptions,
) -> AppResult<Vec<String>> {
    let sftp = session_of(state, id)?;
    let mut tids = Vec::new();

    for local in local_paths {
        let tid = uuid::Uuid::new_v4().to_string();
        let ctrl = register(&tid, id, opts.skip_completed, opts.verify, opts.sync_newer);
        tids.push(tid.clone());

        let sftp = sftp.clone();
        let sink = sink.clone();
        let remote_dir = remote_dir.clone();
        let original_name = base_name(&local);
        let path = PathBuf::from(&local);

        tokio::spawn(async move {
            // 「保留两者」：目标已存在时自动找下一个编号名，目录冲突也落成独立副本
            let name = if opts.rename_conflicts {
                unique_remote_name(&sftp, &remote_dir, &original_name).await
            } else {
                original_name
            };
            let is_dir = tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_dir());

            if is_dir {
                upload_tree(&sink, &sftp, &path, &remote_dir, &name, &tid, &ctrl).await;
            } else {
                upload_one(&sink, &sftp, &path, &remote_dir, &name, &tid, &ctrl).await;
            }
            finish(&tid);
        });
    }

    Ok(tids)
}

async fn upload_one(
    sink: &Arc<dyn EventSink>,
    sftp: &SftpSession,
    path: &Path,
    remote_dir: &str,
    name: &str,
    tid: &str,
    ctrl: &TransferControl,
) {
    let total = tokio::fs::metadata(path).await.map_or(0, |m| m.len());
    let remote = join_remote(remote_dir, name);
    let part = remote_part(&remote);
    let mut prog = progress_of(tid, name, "up", remote.clone(), total, 1);
    sink.transfer(prog.clone());

    let result: AppResult<()> = async {
        // 先排队拿并发槽；取消 / 暂停在排队期间同样生效
        checkpoint(sink, ctrl, &mut prog).await?;
        // 上一轮中断时留下的临时文件决定从哪继续；用户看到的是"接着传"而不是从 0
        let offset = remote_resume_offset(sftp, &part, total).await;
        if offset > 0 {
            prog.transferred = offset;
            sink.transfer(prog.clone());
        }

        let mut src = tokio::fs::File::open(path)
            .await
            .map_err(|e| format!("打开本地文件失败：{e}"))?;
        if offset > 0 {
            src.seek(SeekFrom::Start(offset))
                .await
                .map_err(|e| format!("定位本地文件失败：{e}"))?;
        }
        // 续传要用 CREATE|WRITE 打开（不截断），从头开始才用 create
        let mut dst = if offset > 0 {
            sftp.open_with_flags(part.as_str(), OpenFlags::WRITE | OpenFlags::CREATE)
                .await
                .map_err(|e| format!("打开远端临时文件失败：{e}"))?
        } else {
            sftp.create(part.as_str())
                .await
                .map_err(|e| format!("创建远端临时文件失败：{e}"))?
        };
        if offset > 0 {
            dst.seek(SeekFrom::Start(offset))
                .await
                .map_err(|e| format!("定位远端临时文件失败：{e}"))?;
        }

        let mut buf = vec![0u8; TRANSFER_CHUNK];
        let mut done: u64 = offset;
        let mut last = Instant::now();
        loop {
            checkpoint(sink, ctrl, &mut prog).await?;
            let n = src
                .read(&mut buf)
                .await
                .map_err(|e| format!("读取本地文件失败：{e}"))?;
            if n == 0 {
                break;
            }
            throttle(sink, ctrl, &mut prog, n).await?;
            dst.write_all(&buf[..n])
                .await
                .map_err(|e| format!("写入远端失败：{e}"))?;
            done += n as u64;
            if last.elapsed() >= TRANSFER_TICK {
                last = Instant::now();
                prog.transferred = done;
                sink.transfer(prog.clone());
            }
        }
        dst.shutdown()
            .await
            .map_err(|e| format!("关闭远端文件失败：{e}"))?;
        commit_remote(sftp, &part, &remote).await?;
        let (mode, mtime) = std::fs::metadata(path).map_or((None, None), |m| local_attrs(&m));
        apply_remote_attrs(sftp, &remote, mode, mtime).await;
        if ctrl.verify_sha256 {
            verify_local_remote(sftp, path, &remote).await?;
        }
        Ok(())
    }
    .await;

    report(sink, prog, &result);
}

#[allow(clippy::too_many_lines)]
async fn upload_tree(
    sink: &Arc<dyn EventSink>,
    sftp: &SftpSession,
    root: &Path,
    remote_dir: &str,
    name: &str,
    tid: &str,
    ctrl: &TransferControl,
) {
    let remote = join_remote(remote_dir, name);

    // 遍历是同步 IO，放到阻塞线程里做，别占着执行器
    let walk_root = root.to_path_buf();
    let tree = match tokio::task::spawn_blocking(move || walk_local(&walk_root)).await {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => return emit_fail(sink, tid, name, "up", &remote, &e),
        Err(_) => return emit_fail(sink, tid, name, "up", &remote, &"遍历本地目录时出错".into()),
    };

    let mut prog = progress_of(
        tid,
        name,
        "up",
        remote.clone(),
        tree.total,
        file_count(tree.files.len()),
    );
    sink.transfer(prog.clone());

    let result: AppResult<()> = async {
        // 先排队拿并发槽，再开始建目录 / 传文件
        checkpoint(sink, ctrl, &mut prog).await?;
        // 先把目录骨架建好，空目录才能原样保留
        ensure_dir(sftp, &remote).await?;
        for d in &tree.dirs {
            ensure_dir(sftp, &join_remote(&remote, d)).await?;
        }

        let mut buf = vec![0u8; TRANSFER_CHUNK];
        let mut done: u64 = 0;
        let mut last = Instant::now();
        for (i, f) in tree.files.iter().enumerate() {
            checkpoint(sink, ctrl, &mut prog).await?;
            let dst_path = join_remote(&remote, &f.rel);
            let part = remote_part(&dst_path);
            // 重试 / 恢复整目录时：已经完整落盘的文件直接跳过，进度照样累计；
            // 开了 SHA-256 校验时跳过前先比对，内容不一致就老老实实重传。
            if ctrl.skip_completed && remote_file_complete(sftp, &dst_path, &part, f.size).await {
                let intact = !ctrl.verify_sha256
                    || verify_local_remote(sftp, Path::new(&f.src), &dst_path)
                        .await
                        .is_ok();
                if intact {
                    done += f.size;
                    prog.transferred = done;
                    prog.done_files = file_count(i + 1);
                    sink.transfer(prog.clone());
                    continue;
                }
            }
            // 增量合并（仅同步较新）：远端已存在且不旧于本地就跳过，进度按已处理补齐
            if ctrl.sync_newer && remote_not_newer(sftp, &dst_path, f.size, f.mtime).await {
                done += f.size;
                prog.transferred = done;
                prog.done_files = file_count(i + 1);
                sink.transfer(prog.clone());
                continue;
            }
            let one: AppResult<()> = async {
                let offset = remote_resume_offset(sftp, &part, f.size).await;
                if offset > 0 {
                    done += offset;
                    prog.transferred = done;
                    sink.transfer(prog.clone());
                }

                let mut src = tokio::fs::File::open(&f.src)
                    .await
                    .map_err(|e| format!("打开 {} 失败：{e}", f.rel))?;
                if offset > 0 {
                    src.seek(SeekFrom::Start(offset))
                        .await
                        .map_err(|e| format!("定位 {} 失败：{e}", f.rel))?;
                }
                let mut dst = if offset > 0 {
                    sftp.open_with_flags(part.as_str(), OpenFlags::WRITE | OpenFlags::CREATE)
                        .await
                        .map_err(|e| format!("打开远端临时 {} 失败：{e}", f.rel))?
                } else {
                    sftp.create(part.as_str())
                        .await
                        .map_err(|e| format!("创建远端 {} 失败：{e}", f.rel))?
                };
                if offset > 0 {
                    dst.seek(SeekFrom::Start(offset))
                        .await
                        .map_err(|e| format!("定位远端临时 {} 失败：{e}", f.rel))?;
                }

                loop {
                    checkpoint(sink, ctrl, &mut prog).await?;
                    let n = src
                        .read(&mut buf)
                        .await
                        .map_err(|e| format!("读取 {} 失败：{e}", f.rel))?;
                    if n == 0 {
                        break;
                    }
                    throttle(sink, ctrl, &mut prog, n).await?;
                    dst.write_all(&buf[..n])
                        .await
                        .map_err(|e| format!("写入远端 {} 失败：{e}", f.rel))?;
                    done += n as u64;
                    if last.elapsed() >= TRANSFER_TICK {
                        last = Instant::now();
                        prog.transferred = done;
                        prog.done_files = file_count(i);
                        sink.transfer(prog.clone());
                    }
                }
                dst.shutdown()
                    .await
                    .map_err(|e| format!("关闭远端 {} 失败：{e}", f.rel))?;
                // 单个文件收尾就替换，整目录中途失败时已传完的文件也是完整的
                commit_remote(sftp, &part, &dst_path).await?;
                apply_remote_attrs(sftp, &dst_path, f.mode, f.mtime).await;
                if ctrl.verify_sha256 {
                    verify_local_remote(sftp, Path::new(&f.src), &dst_path).await?;
                }
                Ok(())
            }
            .await;
            if let Err(e) = one {
                if e.to_string() == CANCELED_ERR {
                    return Err(e);
                }
                let dir_rel = f.rel.rsplit_once('/').map_or("", |(d, _)| d);
                let target_dir = if dir_rel.is_empty() {
                    remote.clone()
                } else {
                    join_remote(&remote, dir_rel)
                };
                prog.failed_files.push(FailedFile {
                    name: f.rel.clone(),
                    error: e.to_string(),
                    source: f.src.clone(),
                    target_dir,
                });
                prog.done_files = file_count(i + 1);
                sink.transfer(prog.clone());
            }
        }
        if !prog.failed_files.is_empty() {
            return Err(format!("{} 个文件传输失败", prog.failed_files.len()).into());
        }
        Ok(())
    }
    .await;

    report(sink, prog, &result);
}

/// 下载落点：本地路径、显示名、远端声明的大小。
#[derive(Clone, Copy)]
struct Dest<'a> {
    path: &'a Path,
    name: &'a str,
    size: u64,
}

/// 下载远端文件或整个目录到本地目录。目录同样合成一条任务。
pub(crate) fn download(
    sink: Arc<dyn EventSink>,
    state: &SshState,
    id: &str,
    remote_paths: Vec<String>,
    local_dir: String,
    opts: TransferOptions,
) -> AppResult<Vec<String>> {
    let sftp = session_of(state, id)?;
    let mut tids = Vec::new();

    for remote in remote_paths {
        let tid = uuid::Uuid::new_v4().to_string();
        let ctrl = register(&tid, id, opts.skip_completed, opts.verify, false);
        tids.push(tid.clone());

        let sftp = sftp.clone();
        let sink = sink.clone();
        let local_dir = local_dir.clone();
        let name = base_name(&remote);

        tokio::spawn(async move {
            let target = PathBuf::from(&local_dir).join(&name);
            // 一次 stat 兼看类型与大小；失败按文件处理，具体错误留给传输阶段报
            let meta = sftp.metadata(remote.as_str()).await.ok();
            let is_dir = meta.as_ref().is_some_and(|m| m.file_type().is_dir());
            let size = meta.as_ref().and_then(|m| m.size).unwrap_or(0);
            let dest = Dest {
                path: &target,
                name: &name,
                size,
            };

            if is_dir {
                download_tree(&sink, &sftp, &remote, &dest, &tid, &ctrl).await;
            } else {
                download_one(&sink, &sftp, &remote, &dest, &tid, &ctrl).await;
            }
            finish(&tid);
        });
    }

    Ok(tids)
}

async fn download_one(
    sink: &Arc<dyn EventSink>,
    sftp: &SftpSession,
    remote: &str,
    dest: &Dest<'_>,
    tid: &str,
    ctrl: &TransferControl,
) {
    let Dest {
        path: target,
        name,
        size,
    } = *dest;
    let mut prog = progress_of(tid, name, "down", target.display().to_string(), size, 1);
    sink.transfer(prog.clone());

    let result: AppResult<()> = async {
        // 先排队拿并发槽；取消 / 暂停在排队期间同样生效
        checkpoint(sink, ctrl, &mut prog).await?;
        let part = local_part(target);
        let offset = local_resume_offset(&part, size);
        if offset > 0 {
            prog.transferred = offset;
            sink.transfer(prog.clone());
        }

        let mut src = sftp
            .open(remote)
            .await
            .map_err(|e| format!("打开远端文件失败：{e}"))?;
        let rmeta = sftp.metadata(remote).await.ok();
        if offset > 0 {
            src.seek(SeekFrom::Start(offset))
                .await
                .map_err(|e| format!("定位远端文件失败：{e}"))?;
        }
        let mut out = if offset > 0 {
            tokio::fs::OpenOptions::new()
                .append(true)
                .open(&part)
                .await
                .map_err(|e| format!("打开本地临时文件失败：{e}"))?
        } else {
            tokio::fs::File::create(&part)
                .await
                .map_err(|e| format!("创建本地临时文件失败：{e}"))?
        };

        let mut buf = vec![0u8; TRANSFER_CHUNK];
        let mut done: u64 = offset;
        let mut last = Instant::now();
        loop {
            checkpoint(sink, ctrl, &mut prog).await?;
            let n = src
                .read(&mut buf)
                .await
                .map_err(|e| format!("读取远端失败：{e}"))?;
            if n == 0 {
                break;
            }
            throttle(sink, ctrl, &mut prog, n).await?;
            out.write_all(&buf[..n])
                .await
                .map_err(|e| format!("写入本地失败：{e}"))?;
            done += n as u64;
            if last.elapsed() >= TRANSFER_TICK {
                last = Instant::now();
                prog.transferred = done;
                sink.transfer(prog.clone());
            }
        }
        out.flush().await.ok();
        commit_local(&part, target)?;
        if let Some(m) = rmeta {
            apply_local_attrs(target, m.permissions.map(|p| p & 0o7777), m.mtime);
        }
        if ctrl.verify_sha256 {
            verify_local_remote(sftp, target, remote).await?;
        }
        Ok(())
    }
    .await;

    report(sink, prog, &result);
}

/// 相对路径拼到本地根下。按 `/` 逐段 join，避免 `a/b` 在 Windows 上被当成一个文件名。
fn local_join(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |p, seg| p.join(seg))
}

#[allow(clippy::too_many_lines)]
async fn download_tree(
    sink: &Arc<dyn EventSink>,
    sftp: &SftpSession,
    remote: &str,
    dest: &Dest<'_>,
    tid: &str,
    ctrl: &TransferControl,
) {
    let Dest {
        path: target, name, ..
    } = *dest;
    let tree = match walk_remote(sftp, remote).await {
        Ok(t) => t,
        Err(e) => {
            let shown = target.display().to_string();
            return emit_fail(sink, tid, name, "down", &shown, &e);
        }
    };

    let mut prog = progress_of(
        tid,
        name,
        "down",
        target.display().to_string(),
        tree.total,
        file_count(tree.files.len()),
    );
    sink.transfer(prog.clone());

    let result: AppResult<()> = async {
        // 先排队拿并发槽，再建本地目录 / 下载文件
        checkpoint(sink, ctrl, &mut prog).await?;
        tokio::fs::create_dir_all(target)
            .await
            .map_err(|e| format!("创建本地目录 {} 失败：{e}", target.display()))?;
        for d in &tree.dirs {
            tokio::fs::create_dir_all(local_join(target, d))
                .await
                .map_err(|e| format!("创建本地目录 {d} 失败：{e}"))?;
        }

        let mut buf = vec![0u8; TRANSFER_CHUNK];
        let mut done: u64 = 0;
        let mut last = Instant::now();
        for (i, f) in tree.files.iter().enumerate() {
            checkpoint(sink, ctrl, &mut prog).await?;
            let dest_path = local_join(target, &f.rel);
            let part = local_part(&dest_path);
            // 重试 / 恢复整目录时跳过上次已经完整落盘的文件；开了校验则先比对再决定是否跳过
            if ctrl.skip_completed && local_file_complete(&dest_path, &part, f.size) {
                let intact = !ctrl.verify_sha256
                    || verify_local_remote(sftp, &dest_path, &f.src).await.is_ok();
                if intact {
                    done += f.size;
                    prog.transferred = done;
                    prog.done_files = file_count(i + 1);
                    sink.transfer(prog.clone());
                    continue;
                }
            }
            let one: AppResult<()> = async {
                let offset = local_resume_offset(&part, f.size);
                if offset > 0 {
                    done += offset;
                    prog.transferred = done;
                    sink.transfer(prog.clone());
                }

                let mut src = sftp
                    .open(f.src.as_str())
                    .await
                    .map_err(|e| format!("打开远端 {} 失败：{e}", f.rel))?;
                if offset > 0 {
                    src.seek(SeekFrom::Start(offset))
                        .await
                        .map_err(|e| format!("定位远端 {} 失败：{e}", f.rel))?;
                }
                let mut out = if offset > 0 {
                    tokio::fs::OpenOptions::new()
                        .append(true)
                        .open(&part)
                        .await
                        .map_err(|e| format!("打开本地临时 {} 失败：{e}", f.rel))?
                } else {
                    tokio::fs::File::create(&part)
                        .await
                        .map_err(|e| format!("创建本地临时 {} 失败：{e}", f.rel))?
                };

                loop {
                    checkpoint(sink, ctrl, &mut prog).await?;
                    let n = src
                        .read(&mut buf)
                        .await
                        .map_err(|e| format!("读取远端 {} 失败：{e}", f.rel))?;
                    if n == 0 {
                        break;
                    }
                    throttle(sink, ctrl, &mut prog, n).await?;
                    out.write_all(&buf[..n])
                        .await
                        .map_err(|e| format!("写入本地 {} 失败：{e}", f.rel))?;
                    done += n as u64;
                    if last.elapsed() >= TRANSFER_TICK {
                        last = Instant::now();
                        prog.transferred = done;
                        prog.done_files = file_count(i);
                        sink.transfer(prog.clone());
                    }
                }
                out.flush().await.ok();
                commit_local(&part, &dest_path)?;
                apply_local_attrs(&dest_path, f.mode, f.mtime);
                if ctrl.verify_sha256 {
                    verify_local_remote(sftp, &dest_path, &f.src).await?;
                }
                Ok(())
            }
            .await;
            if let Err(e) = one {
                if e.to_string() == CANCELED_ERR {
                    return Err(e);
                }
                let target_dir = dest_path.parent().unwrap_or(target).display().to_string();
                prog.failed_files.push(FailedFile {
                    name: f.rel.clone(),
                    error: e.to_string(),
                    source: f.src.clone(),
                    target_dir,
                });
                prog.done_files = file_count(i + 1);
                sink.transfer(prog.clone());
            }
        }
        if !prog.failed_files.is_empty() {
            return Err(format!("{} 个文件传输失败", prog.failed_files.len()).into());
        }
        Ok(())
    }
    .await;

    report(sink, prog, &result);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perm_string_formats_unix_mode() {
        assert_eq!(perm_string(Some(0o755), true), "drwxr-xr-x");
        assert_eq!(perm_string(Some(0o644), false), "-rw-r--r--");
        assert_eq!(perm_string(None, true), "drwxr-xr-x");
    }

    #[test]
    fn checked_mode_rejects_bits_above_7777() {
        assert_eq!(checked_mode(0o644).unwrap(), 0o644);
        assert_eq!(checked_mode(0o4755).unwrap(), 0o4755, "setuid 是允许的");
        assert!(checked_mode(0o10_0644).is_err(), "文件类型位不能写进权限");
    }

    #[test]
    fn attrs_of_strips_type_bits_and_reads_dir() {
        let meta = russh_sftp::protocol::FileAttributes {
            size: Some(12),
            uid: Some(0),
            user: Some("root".into()),
            gid: Some(0),
            group: Some("root".into()),
            permissions: Some(0o040_755),
            atime: None,
            mtime: None,
        };
        let a = attrs_of("/tmp", &meta);
        assert_eq!(a.mode, 0o755);
        assert!(a.dir);
        assert_eq!(a.user, "root");
    }

    #[test]
    fn join_remote_handles_trailing_slash() {
        assert_eq!(join_remote("/root", "a.txt"), "/root/a.txt");
        assert_eq!(join_remote("/root/", "a.txt"), "/root/a.txt");
        assert_eq!(join_remote("", "a.txt"), "/a.txt");
    }

    #[test]
    fn base_name_takes_last_segment() {
        assert_eq!(base_name("/var/log/syslog"), "syslog");
        assert_eq!(base_name("C:\\Users\\qb\\a.txt"), "a.txt");
    }

    #[test]
    fn detects_utf8_and_gbk() {
        let text =
            "这是一段用于编码探测的中文文本，样本要足够长，否则统计模型容易猜偏到别的编码上去。";
        assert_eq!(detect_encoding(text.as_bytes()).name(), "UTF-8");
        let (gbk, _, _) = encoding_rs::GBK.encode(text);
        assert_eq!(detect_encoding(gbk.as_ref()).name(), "GBK");
    }

    #[test]
    fn detects_bom_over_content() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"plain ascii");
        assert_eq!(detect_encoding(&bytes).name(), "UTF-8");
    }

    #[test]
    fn child_rel_has_no_leading_slash() {
        assert_eq!(child_rel("", "a.txt"), "a.txt");
        assert_eq!(child_rel("sub", "a.txt"), "sub/a.txt");
    }

    #[test]
    fn local_join_splits_each_segment() {
        let root = Path::new("/tmp/root");
        assert_eq!(
            local_join(root, "sub/deep/a.txt"),
            root.join("sub").join("deep").join("a.txt")
        );
    }

    #[test]
    fn walks_local_tree_with_nested_dirs() {
        let root = std::env::temp_dir().join(format!("coreterm-walk-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("sub/deep")).unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::write(root.join("a.txt"), b"12345").unwrap();
        std::fs::write(root.join("sub/b.txt"), b"abc").unwrap();
        std::fs::write(root.join("sub/deep/c.bin"), [0u8; 10]).unwrap();

        let tree = walk_local(&root).unwrap();
        assert_eq!(tree.files.len(), 3);
        assert_eq!(tree.total, 18);
        // 空目录也要在清单里，否则下载出来的结构和远端不一致
        assert_eq!(tree.dirs.len(), 3);

        let mut rels: Vec<&str> = tree.files.iter().map(|f| f.rel.as_str()).collect();
        rels.sort_unstable();
        assert_eq!(rels, vec!["a.txt", "sub/b.txt", "sub/deep/c.bin"]);

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn part_files_sit_next_to_target() {
        // 同目录才有机会走 rename 原子替换
        assert_eq!(remote_part("/srv/a/b.zip"), "/srv/a/b.zip.coreterm-part");
        let target = Path::new("/tmp/a/b.zip");
        assert_eq!(local_part(target), Path::new("/tmp/a/b.zip.coreterm-part"));
    }

    #[test]
    fn resume_offset_reuses_partial_file() {
        let dir = std::env::temp_dir().join(format!("coreterm-part-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("x.bin.coreterm-part");

        // 没有临时文件：从头开始
        assert_eq!(local_resume_offset(&part, 100), 0);

        // 有半截：接着传
        std::fs::write(&part, vec![0u8; 40]).unwrap();
        assert_eq!(local_resume_offset(&part, 100), 40);

        // 已经完整：偏移等于总长，剩下的循环读不到数据直接收尾
        std::fs::write(&part, vec![0u8; 100]).unwrap();
        assert_eq!(local_resume_offset(&part, 100), 100);

        // 比目标还大：说明源文件变小了，残留作废
        std::fs::write(&part, vec![0u8; 120]).unwrap();
        assert_eq!(local_resume_offset(&part, 100), 0);
        assert!(!part.exists());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apply_local_attrs_restores_mtime() {
        let dir = std::env::temp_dir().join(format!("coreterm-attrs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("a.txt");
        std::fs::write(&target, b"x").unwrap();
        apply_local_attrs(&target, None, Some(1_234_567_890));
        let meta = std::fs::metadata(&target).unwrap();
        let (_, mtime) = local_attrs(&meta);
        assert_eq!(mtime, Some(1_234_567_890));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn local_file_complete_requires_size_match_and_no_part() {
        let dir = std::env::temp_dir().join(format!("coreterm-skip-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("a.bin");
        let part = local_part(&target);

        // 目标还不存在：不算完成
        assert!(!local_file_complete(&target, &part, 5));

        // 大小一致且没有残留临时文件：跳过
        std::fs::write(&target, b"hello").unwrap();
        assert!(local_file_complete(&target, &part, 5));

        // 大小不一致：不能跳过
        assert!(!local_file_complete(&target, &part, 6));

        // 同名同大小但还有 .part（上次覆盖中断）：必须继续续传，不能跳过
        std::fs::write(&part, b"he").unwrap();
        assert!(!local_file_complete(&target, &part, 5));

        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod conflict_tests {
    use super::numbered_name;

    #[test]
    fn numbered_name_keeps_extension_and_handles_dotfiles() {
        assert_eq!(numbered_name("a.txt", 1), "a (1).txt");
        assert_eq!(numbered_name("archive.tar.gz", 2), "archive.tar (2).gz");
        assert_eq!(numbered_name(".bashrc", 1), ".bashrc (1)");
        assert_eq!(numbered_name("README", 1), "README (1)");
    }
}

#[cfg(test)]
mod sync_newer_tests {
    use super::local_is_newer;

    #[test]
    fn newer_file_overwrites_older_or_skips_same_or_remote_newer() {
        // 两边都有 mtime：严格按时间，同秒再看大小
        assert!(local_is_newer(10, Some(200), 5, 100));
        assert!(!local_is_newer(10, Some(100), 5, 200));
        assert!(!local_is_newer(10, Some(100), 10, 100));
        assert!(local_is_newer(11, Some(100), 10, 100));
        // 缺 mtime 时退化为大小比较
        assert!(local_is_newer(11, None, 10, 100));
        assert!(local_is_newer(11, Some(100), 10, 0));
        assert!(!local_is_newer(10, None, 10, 100));
    }
}
