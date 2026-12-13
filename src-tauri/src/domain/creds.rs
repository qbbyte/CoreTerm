//! 密码托管：写入操作系统凭据库（Windows Credential Manager / macOS Keychain /
//! Linux Secret Service），由系统按当前登录用户加密，不落在应用自己的文件里。

use keyring::Entry;
use serde::Serialize;

use crate::config::CRED_SERVICE;
use crate::error::{AppError, AppResult};

fn entry(host: &str, port: u16, user: &str) -> AppResult<Entry> {
    let account = format!("{user}@{host}:{port}");
    Entry::new(CRED_SERVICE, &account).map_err(|e| AppError::other(format!("打开凭据库失败：{e}")))
}

/// 写入系统凭据库。
pub(crate) fn save(host: &str, port: u16, user: &str, password: &str) -> AppResult<()> {
    if password.is_empty() {
        return Err("密码为空".into());
    }
    entry(host, port, user)?
        .set_password(password)
        .map_err(|e| AppError::other(format!("保存到系统凭据库失败：{e}")))
}

/// 取不到（没保存过）时返回空字符串而不是报错，前端据此回退到手输。
#[derive(Serialize)]
pub struct CredResult {
    pub password: String,
    pub found: bool,
}

/// 读取密码；未保存时 `found = false`。
pub(crate) fn get(host: &str, port: u16, user: &str) -> CredResult {
    match entry(host, port, user).and_then(|e| {
        e.get_password()
            .map_err(|err| AppError::other(format!("读取凭据失败：{err}")))
    }) {
        Ok(password) => CredResult {
            password,
            found: true,
        },
        Err(_) => CredResult {
            password: String::new(),
            found: false,
        },
    }
}

/// 删除密码；本来就不存在不算失败。
pub(crate) fn delete(host: &str, port: u16, user: &str) -> AppResult<()> {
    let e = entry(host, port, user)?;
    match e.delete_credential() {
        // 本来就没有，不算失败
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(AppError::other(format!("删除凭据失败：{err}"))),
    }
}

/// 私钥口令的条目：按私钥文件路径存，一把密钥在多个主机上共用一个口令。
///
/// 路径原样作为 account 的一部分，不做规范化：用户在会话里选的是哪个路径，
/// 下次回填就用哪个，避免 `~` 展开与否导致「明明记住了却取不到」。
fn pass_entry(key_path: &str) -> AppResult<Entry> {
    let path = key_path.trim();
    if path.is_empty() {
        return Err("私钥路径为空".into());
    }
    Entry::new(CRED_SERVICE, &format!("key:{path}"))
        .map_err(|e| AppError::other(format!("打开凭据库失败：{e}")))
}

/// 记住私钥口令（加密私钥才需要）。
pub(crate) fn save_passphrase(key_path: &str, passphrase: &str) -> AppResult<()> {
    if passphrase.is_empty() {
        return Err("口令为空".into());
    }
    pass_entry(key_path)?
        .set_password(passphrase)
        .map_err(|e| AppError::other(format!("保存私钥口令失败：{e}")))
}

/// 读取私钥口令；没存过时 `found = false`，前端照常弹输入框。
pub(crate) fn get_passphrase(key_path: &str) -> CredResult {
    match pass_entry(key_path).and_then(|e| {
        e.get_password()
            .map_err(|err| AppError::other(format!("读取私钥口令失败：{err}")))
    }) {
        Ok(password) => CredResult {
            password,
            found: true,
        },
        Err(_) => CredResult {
            password: String::new(),
            found: false,
        },
    }
}

/// 删除私钥口令；本来就不存在不算失败。
pub(crate) fn delete_passphrase(key_path: &str) -> AppResult<()> {
    match pass_entry(key_path)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(AppError::other(format!("删除私钥口令失败：{err}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_roundtrip() {
        let (h, p, u) = ("coreterm-test.local", 2222, "tester");
        // 先清干净，避免上次残留干扰
        let _ = delete(h, p, u);

        save(h, p, u, "s3cret!").expect("写入系统凭据库失败");

        let got = get(h, p, u);
        assert!(got.found, "写入后应能读到");
        assert_eq!(got.password, "s3cret!");

        delete(h, p, u).expect("删除失败");
        let gone = get(h, p, u);
        assert!(!gone.found, "删除后不应再读到");
    }

    #[test]
    fn passphrase_roundtrip() {
        // 口令按私钥路径存，和密码的键完全分开；这里用不存在的路径也应当能存取
        let path = r"C:\coreterm-test\id_ed25519";
        let _ = delete_passphrase(path);

        save_passphrase(path, "p@ss").expect("写入口令失败");
        let got = get_passphrase(path);
        assert!(got.found);
        assert_eq!(got.password, "p@ss");

        delete_passphrase(path).expect("删除口令失败");
        assert!(!get_passphrase(path).found);
    }
}
