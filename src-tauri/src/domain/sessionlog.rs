//! 会话日志：把终端输出原样追加到文件。
//!
//! 排障时最常问的是「刚才那台机器到底输出了什么」，而回滚缓冲只在内存里，
//! 关掉标签就没了。这里把 `pty:data` 的原始字节直接落盘（ANSI 颜色与光标控制
//! 都保留），事后 `cat` 或用支持 ANSI 的编辑器打开就能还原现场。
//!
//! 接在输出通道上的原因：SSH 终端与本地终端共用 `pty:data`，接一次两边都覆盖，
//! 不用在两个读循环里各写一遍。没开记录的会话在表里查不到，前置一次哈希查找就返回。
//!
//! 一个会话一个文件、文件名带时间戳：重连不会被上一次覆盖，也不做追加 ——
//! 混在一起的历史连接既难读也难按需删。
//!
//! 保留策略：设置里可以限定「最多保留 N 份」，超过时按修改时间从旧到新删，
//! 正在录制的文件永远不删；也可以手动清空。默认不限制（`keep = 0`），
//! 行为与旧版一致，不会在用户没设置之前悄悄删文件。

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::config::{app_dir, LOG_DIR};
use crate::error::{AppError, AppResult};

/// 单份日志的写缓冲大小。终端输出按包进来时先攒在内存里，攒满或停录时
/// 才真正落盘，避免一条 `cat` 刷屏带出上千次小写入系统调用。
const WRITE_BUFFER: usize = 64 * 1024;

/// 一份打开着的日志：缓冲写入器 + 它对应的文件路径（清理时要避开正在写的文件）。
#[derive(Debug)]
struct OpenLog {
    writer: BufWriter<File>,
    path: PathBuf,
}

/// 会话 id → 打开着的日志文件（带缓冲）。
///
/// 句柄留在表里，每条输出直接写，不重新 open：一条命令刷几千行时
/// 反复开关文件的代价比写本身还大。
#[derive(Debug, Default)]
pub struct SessionLogState {
    files: Mutex<HashMap<String, OpenLog>>,
}

/// 日志目录的占用情况（设置面板展示用）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogStats {
    /// 日志文件个数（只数 `.log`）
    pub count: usize,
    /// 总字节数
    pub bytes: u64,
}

/// 日志目录：`<app_dir>/logs`。
pub(crate) fn logs_dir() -> PathBuf {
    app_dir().join(LOG_DIR)
}

/// 日志目录路径（设置面板展示用）。
pub(crate) fn dir_string() -> String {
    logs_dir().display().to_string()
}

/// 起一份日志，返回落盘路径。
///
/// `name` 只是会话名，路径与扩展名由这里决定 —— 前端不该有指定目录的能力。
pub(crate) fn start(state: &SessionLogState, id: &str, name: &str) -> AppResult<String> {
    let dir = logs_dir();
    fs::create_dir_all(&dir).map_err(|e| AppError::other(format!("创建日志目录失败：{e}")))?;
    let (path, file) = create_file(&dir, &safe_stem(name))?;
    let mut files = state
        .files
        .lock()
        .map_err(|_| AppError::other("会话日志表锁定失败"))?;
    // 同一会话重复开始（理论上不会发生）：旧句柄被替换即关闭（BufWriter 先刷盘），先前的文件原样留着
    let shown = path.display().to_string();
    files.insert(
        id.to_string(),
        OpenLog {
            writer: BufWriter::with_capacity(WRITE_BUFFER, file),
            path,
        },
    );
    Ok(shown)
}

/// 追加一段原始输出字节。
///
/// 写失败（磁盘满、文件被外部删掉）只是「这段没记上」，绝不能反过来影响终端：
/// 日志是旁路功能，终端该显示什么还得显示什么。数据进的是缓冲，
/// 攒满 64KB 自动落盘，停录时由 [`stop`] 刷盘并关闭。
pub(crate) fn append(state: &SessionLogState, id: &str, bytes: &[u8]) {
    let Ok(mut files) = state.files.lock() else {
        return;
    };
    let Some(entry) = files.get_mut(id) else {
        return;
    };
    if entry.writer.write_all(bytes).is_err() {
        // 写不进就收掉这份日志：留着句柄只会每来一包再失败一次
        files.remove(id);
    }
}

/// 结束记录：先刷盘再关闭文件，之后同一会话的输出不再落盘。
pub(crate) fn stop(state: &SessionLogState, id: &str) {
    if let Ok(mut files) = state.files.lock() {
        if let Some(mut entry) = files.remove(id) {
            let _ = entry.writer.flush();
        }
    }
}

/// 日志目录里一份候选日志的元信息。
struct LogFile {
    path: PathBuf,
    /// 最后修改时间（毫秒时间戳），排序用；取不到时间戳的当作最旧
    modified_ms: u128,
    size: u64,
}

/// 扫日志目录：只认 `.log` 文件，按修改时间从新到旧排。
///
/// 目录不存在（还没开过日志）返回空表；单个文件 stat 失败直接跳过，
/// 不让一份坏文件拖垮整次清理。
fn scan(dir: &Path) -> Vec<LogFile> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("log") || !path.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis());
        out.push(LogFile {
            path,
            modified_ms,
            size: meta.len(),
        });
    }
    // 新的在前；同一毫秒内建的按文件名倒序，保证每次顺序一致
    out.sort_by(|a, b| {
        b.modified_ms
            .cmp(&a.modified_ms)
            .then_with(|| b.path.file_name().cmp(&a.path.file_name()))
    });
    out
}

/// 正在录制的日志路径集合：清理时必须跳过，删到一半的文件只会两头落空。
fn active_paths(state: &SessionLogState) -> HashSet<PathBuf> {
    state
        .files
        .lock()
        .map(|files| files.values().map(|e| e.path.clone()).collect())
        .unwrap_or_default()
}

/// 日志目录当前的文件数与总字节数。
pub(crate) fn stats() -> LogStats {
    let files = scan(&logs_dir());
    LogStats {
        count: files.len(),
        bytes: files.iter().map(|f| f.size).sum(),
    }
}

/// 按「最多保留 `keep` 份」清理旧日志，返回删掉的份数。
///
/// `keep == 0` 表示不限制（默认），直接返回 0。正在录制的文件无论排第几都不删，
/// 其余按修改时间从旧到新删到只剩 `keep` 份为止。删某个文件失败（被别的程序占用）
/// 只跳过它，继续处理后面的。
pub(crate) fn prune(state: &SessionLogState, keep: usize) -> u32 {
    prune_in(&logs_dir(), &active_paths(state), keep)
}

/// 清空全部历史日志（不删正在录制的），返回删掉的份数。
pub(crate) fn clear(state: &SessionLogState) -> u32 {
    clear_in(&logs_dir(), &active_paths(state))
}

/// [`prune`] 的纯目录版本：不碰全局状态，单测可以直接在临时目录上跑。
fn prune_in(dir: &Path, active: &HashSet<PathBuf>, keep: usize) -> u32 {
    if keep == 0 {
        return 0;
    }
    let files = scan(dir);
    let mut deleted = 0;
    for file in files.into_iter().skip(keep) {
        if active.contains(&file.path) {
            continue;
        }
        if fs::remove_file(&file.path).is_ok() {
            deleted += 1;
        }
    }
    deleted
}

/// [`clear`] 的纯目录版本。
fn clear_in(dir: &Path, active: &HashSet<PathBuf>) -> u32 {
    let mut deleted = 0;
    for file in scan(dir) {
        if active.contains(&file.path) {
            continue;
        }
        if fs::remove_file(&file.path).is_ok() {
            deleted += 1;
        }
    }
    deleted
}

/// 会话名 → 合法文件名主干。
///
/// Windows 不允许 `\ / : * ? " < > |`，控制字符在文件名里也没有意义；
/// 首尾的空格与点在 Windows 上会被静默截掉，干脆自己先去掉。
fn safe_stem(name: &str) -> String {
    const BAD: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || BAD.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // 80 个字符足够看出是哪台机器，再长就有撞上 Windows 260 字符路径上限的风险
    let stem: String = cleaned
        .trim_matches(|c: char| c == ' ' || c == '.')
        .trim()
        .chars()
        .take(80)
        .collect();
    if stem.is_empty() {
        return "session".to_string();
    }
    stem
}

/// 在 `dir` 下新建一个不重名的 `.log`，返回路径与句柄。
///
/// 用 `create_new` 而不是先 `exists()` 再建：同一秒里连开两个同名会话时，
/// 「查完再建」会两个都认为自己是第一个，`create_new` 让第二次直接失败重试。
fn create_file(dir: &Path, stem: &str) -> AppResult<(PathBuf, File)> {
    for n in 1..=100 {
        let name = if n == 1 {
            format!("{stem}.log")
        } else {
            format!("{stem}-{n}.log")
        };
        let path = dir.join(name);
        match OpenOptions::new().create_new(true).append(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            // 已被别的连接占了：往后顺延一个序号，什么都不做就是进入下一轮
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(AppError::other(format!("创建会话日志失败：{e}"))),
        }
    }
    Err(AppError::other(format!(
        "同名日志太多，无法为 {stem} 新建文件"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_chars_become_underscores() {
        assert_eq!(safe_stem("生产/Web:01"), "生产_Web_01");
        assert_eq!(safe_stem(r#"a\b*c?"d<e>f|g"#), "a_b_c__d_e_f_g");
    }

    #[test]
    fn blank_name_falls_back_and_trims() {
        assert_eq!(safe_stem("   "), "session");
        assert_eq!(safe_stem("..."), "session");
        // 首尾的点与空格在 Windows 上会被截掉，自己先去掉
        assert_eq!(safe_stem(" .web-01. "), "web-01");
    }

    #[test]
    fn long_name_is_capped() {
        assert_eq!(safe_stem(&"x".repeat(200)).chars().count(), 80);
    }

    #[test]
    fn second_file_in_same_second_gets_suffix() {
        let dir = std::env::temp_dir().join(format!("coreterm-log-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("建临时目录");
        let (p1, f1) = create_file(&dir, "web-01").expect("第一个文件");
        let (p2, _f2) = create_file(&dir, "web-01").expect("第二个文件");
        drop(f1);
        assert_eq!(p1.file_name().unwrap(), "web-01.log");
        assert_eq!(p2.file_name().unwrap(), "web-01-2.log");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_writes_raw_bytes_and_stop_flushes() {
        let dir = std::env::temp_dir().join(format!("coreterm-log-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("建临时目录");
        let (path, file) = create_file(&dir, "raw").expect("建文件");
        let state = SessionLogState::default();
        state.files.lock().unwrap().insert(
            "sid".to_string(),
            OpenLog {
                writer: BufWriter::with_capacity(WRITE_BUFFER, file),
                path: path.clone(),
            },
        );

        // 原始字节照原样落盘：颜色转义与中文都不做任何加工
        append(&state, "sid", b"\x1b[31m\xe4\xb8\xad\x1b[0m");
        // 只有 10 字节，还在缓冲里没落盘 —— 停录必须负责刷出去
        append(&state, "sid", b"tail");
        stop(&state, "sid");
        // 停掉之后再来的数据不该再写进去
        append(&state, "sid", b"late");

        let written = fs::read(&path).expect("读回日志");
        assert_eq!(written, b"\x1b[31m\xe4\xb8\xad\x1b[0mtail");
        let _ = fs::remove_dir_all(&dir);
    }

    /// 建一个临时日志目录并塞入若干假日志文件，返回目录
    fn seed(names: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("coreterm-log-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("建临时目录");
        for n in names {
            fs::write(dir.join(n), b"x").expect("写假日志");
        }
        dir
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut out: Vec<String> = scan(dir)
            .into_iter()
            .filter_map(|f| f.path.file_name()?.to_str().map(str::to_string))
            .collect();
        out.sort();
        out
    }

    #[test]
    fn prune_keeps_the_newest_and_skips_non_logs() {
        let dir = seed(&["a.log", "b.log", "c.log", "readme.txt"]);
        assert_eq!(prune_in(&dir, &HashSet::new(), 2), 1);
        assert_eq!(names_in(&dir), vec!["b.log", "c.log"]);
        // 非 .log 文件不参与统计，也不会被清理误删
        assert!(dir.join("readme.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_zero_means_unlimited() {
        let dir = seed(&["a.log", "b.log", "c.log"]);
        assert_eq!(prune_in(&dir, &HashSet::new(), 0), 0);
        assert_eq!(names_in(&dir).len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_never_deletes_active_logs() {
        let dir = seed(&["a.log", "b.log", "c.log"]);
        // a.log 正在录制：即使排在「保留」之外也不能删
        let active: HashSet<PathBuf> = [dir.join("a.log")].into_iter().collect();
        assert_eq!(prune_in(&dir, &active, 1), 1);
        assert_eq!(names_in(&dir), vec!["a.log", "c.log"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_removes_history_but_keeps_active() {
        let dir = seed(&["a.log", "b.log", "c.log"]);
        let active: HashSet<PathBuf> = [dir.join("c.log")].into_iter().collect();
        assert_eq!(clear_in(&dir, &active), 2);
        assert_eq!(names_in(&dir), vec!["c.log"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
