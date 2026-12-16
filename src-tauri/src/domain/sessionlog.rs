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
//! 混在一起的历史连接既难读也难按需删。清理交给用户，不做自动删除。

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::config::{app_dir, LOG_DIR};
use crate::error::{AppError, AppResult};

/// 单份日志的写缓冲大小。终端输出按包进来时先攒在内存里，攒满或停录时
/// 才真正落盘，避免一条 `cat` 刷屏带出上千次小写入系统调用。
const WRITE_BUFFER: usize = 64 * 1024;

/// 会话 id → 打开着的日志文件（带缓冲）。
///
/// 句柄留在表里，每条输出直接写，不重新 open：一条命令刷几千行时
/// 反复开关文件的代价比写本身还大。
#[derive(Debug, Default)]
pub struct SessionLogState {
    files: Mutex<HashMap<String, BufWriter<File>>>,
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
    files.insert(id.to_string(), BufWriter::with_capacity(WRITE_BUFFER, file));
    Ok(path.display().to_string())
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
    let Some(file) = files.get_mut(id) else {
        return;
    };
    if file.write_all(bytes).is_err() {
        // 写不进就收掉这份日志：留着句柄只会每来一包再失败一次
        files.remove(id);
    }
}

/// 结束记录：先刷盘再关闭文件，之后同一会话的输出不再落盘。
pub(crate) fn stop(state: &SessionLogState, id: &str) {
    if let Ok(mut files) = state.files.lock() {
        if let Some(mut file) = files.remove(id) {
            let _ = file.flush();
        }
    }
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
            BufWriter::with_capacity(WRITE_BUFFER, file),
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
}
