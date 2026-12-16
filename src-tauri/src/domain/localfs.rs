use serde::Serialize;
use std::path::Path;

/// 终端日志一次能导出多大。回滚缓冲通常只有几 MB，这里只是防手滑。
const MAX_EXPORT_BYTES: usize = 32 * 1024 * 1024;

/// 会话包（加密的 JSON）不该有这么大；超过基本是选错文件。
const MAX_IMPORT_BYTES: u64 = 4 * 1024 * 1024;

/// 拖入文件的本地信息：拖拽事件只给路径，大小和目录标记要在主进程问文件系统
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalFileInfo {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub dir: bool,
    pub exists: bool,
    /// 最后修改时间（毫秒，Unix 纪元）。外部编辑器回传靠它判断"用户存过盘"
    pub mtime: u64,
}

/// 批量查询本地路径的真实信息；取不到的标 `exists = false`。
pub(crate) fn stat(paths: Vec<String>) -> Vec<LocalFileInfo> {
    paths
        .into_iter()
        .map(|p| {
            let path = Path::new(&p);
            let md = std::fs::metadata(path).ok();
            let name = path
                .file_name()
                .map_or_else(|| p.clone(), |s| s.to_string_lossy().into_owned());
            let mtime = md
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
            LocalFileInfo {
                name,
                size: md.as_ref().map_or(0, std::fs::Metadata::len),
                dir: md.as_ref().is_some_and(std::fs::Metadata::is_dir),
                exists: md.is_some(),
                path: p,
                mtime,
            }
        })
        .collect()
}

/// 本地目录里的一项，供 SFTP 双栏的「本机」侧使用。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalEntry {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub dir: bool,
    pub mtime: u64,
}

/// 列出本地目录：目录在前，同类按名称排序；单项读不到就跳过，不让整列失败。
pub(crate) fn list_dir(path: &str) -> Result<Vec<LocalEntry>, String> {
    let root = Path::new(path);
    if !root.is_absolute() {
        return Err("本地路径必须是绝对路径".to_string());
    }
    let rd = std::fs::read_dir(root).map_err(|e| format!("打开 {path} 失败：{e}"))?;
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let Ok(md) = ent.metadata() else { continue };
        let mtime = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
        let dir = md.is_dir();
        out.push(LocalEntry {
            name: ent.file_name().to_string_lossy().into_owned(),
            path: ent.path().to_string_lossy().into_owned(),
            size: if dir { 0 } else { md.len() },
            dir,
            mtime,
        });
    }
    out.sort_by(|a, b| match (a.dir, b.dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });
    Ok(out)
}

/// 写一段文本到本地文件（导出终端日志）。
///
/// 只接受绝对路径：导出走系统保存对话框，路径由用户选，这里不做目录推导。
pub(crate) fn write_text(path: &str, text: &str) -> Result<(), String> {
    if !Path::new(path).is_absolute() {
        return Err("导出路径必须是绝对路径".to_string());
    }
    if text.len() > MAX_EXPORT_BYTES {
        return Err(format!(
            "内容超过 {} MB，先清屏或减少回滚行数",
            MAX_EXPORT_BYTES / 1024 / 1024
        ));
    }
    std::fs::write(path, text).map_err(|e| format!("写入 {path} 失败：{e}"))
}

/// 读一段文本（导入会话包）。
///
/// 比 `write_text` 收得更紧：会话包是用户自己选的单个文件，超过 4 MB 基本是选错了，
/// 与其把几十 MB 的日志读进内存再解密失败，不如直接说清楚。
pub(crate) fn read_text(path: &str) -> Result<String, String> {
    if !Path::new(path).is_absolute() {
        return Err("导入路径必须是绝对路径".to_string());
    }
    let md = std::fs::metadata(path).map_err(|e| format!("打开 {path} 失败：{e}"))?;
    if !md.is_file() {
        return Err(format!("{path} 不是一个文件"));
    }
    if md.len() > MAX_IMPORT_BYTES {
        return Err(format!(
            "文件超过 {} MB，看起来不是会话包",
            MAX_IMPORT_BYTES / 1024 / 1024
        ));
    }
    std::fs::read_to_string(path).map_err(|e| format!("读取 {path} 失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_dir_rejects_relative_path() {
        assert!(list_dir("relative/path").is_err());
    }

    #[test]
    fn list_dir_puts_dirs_before_files() {
        let base = std::env::temp_dir().join(format!("coreterm-list-{}", std::process::id()));
        std::fs::create_dir_all(base.join("zd")).unwrap();
        std::fs::write(base.join("af.txt"), b"x").unwrap();

        let got = list_dir(&base.to_string_lossy()).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].name, "zd");
        assert!(got[0].dir);
        assert_eq!(got[1].name, "af.txt");
        assert_eq!(got[1].size, 1);

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn read_text_round_trip_and_guards() {
        let base = std::env::temp_dir().join(format!("coreterm-read-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join("bundle.json");
        std::fs::write(&file, "{\"a\":1}").unwrap();

        assert_eq!(read_text(&file.to_string_lossy()).unwrap(), "{\"a\":1}");
        assert!(read_text("relative.json").is_err());
        assert!(read_text(&base.to_string_lossy()).is_err(), "目录不是文件");

        std::fs::remove_dir_all(base).ok();
    }
}
