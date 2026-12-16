//! 统一错误类型。
//!
//! 命令层一律返回 `AppResult<T>`，序列化成 `{ kind, message }`：
//! `kind` 供前端做分支（例如弹指纹确认框），`message` 直接展示给用户。
//! 主机密钥类的错误额外带上 host / port / fingerprint 等字段。
//!
//! 业务函数内部仍可以继续用 `format!` 造人话错误，`?` 会自动经
//! `From<String>` 收敛成 `AppError::Other`，不必到处写 `map_err`。

use serde::ser::{Serialize, SerializeMap, Serializer};

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, thiserror::Error)]
pub enum AppError {
    /// 其它业务错误，`message` 已经是能直接给用户看的文案。
    #[error("{message}")]
    Other { message: String },

    /// 会话不存在或已关闭，前端据此提示重连。
    #[error("{message}")]
    NotConnected { message: String },

    /// 首次连接该主机，指纹待用户确认。
    #[error("主机 {host}:{port} 的主机指纹尚未信任")]
    HostKeyUnknown {
        host: String,
        port: u16,
        fingerprint: String,
        key_type: String,
    },

    /// 主机指纹与 `known_hosts` 记录不一致，可能是中间人，也可能是服务器重装。
    #[error("主机 {host}:{port} 的主机指纹与已知记录不一致")]
    HostKeyMismatch {
        host: String,
        port: u16,
        fingerprint: String,
        stored_fingerprint: String,
    },
}

impl AppError {
    /// 通用业务错误。
    pub fn other(message: impl Into<String>) -> Self {
        Self::Other {
            message: message.into(),
        }
    }

    /// 会话不存在/已关闭。
    pub fn not_connected(message: impl Into<String>) -> Self {
        Self::NotConnected {
            message: message.into(),
        }
    }

    /// 序列化到前端时使用的判别标识。
    pub fn kind(&self) -> &'static str {
        match self {
            Self::HostKeyUnknown { .. } => "hostKeyUnknown",
            Self::HostKeyMismatch { .. } => "hostKeyMismatch",
            Self::NotConnected { .. } => "notConnected",
            Self::Other { .. } => "other",
        }
    }
}

/// 让 `format!(...)` / `"字面量".into()` 这类既有写法可以直接 `?`。
impl From<String> for AppError {
    fn from(message: String) -> Self {
        Self::Other { message }
    }
}

impl From<&str> for AppError {
    fn from(message: &str) -> Self {
        Self::Other {
            message: message.to_string(),
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", self.kind())?;
        map.serialize_entry("message", &self.to_string())?;
        match self {
            Self::HostKeyUnknown {
                host,
                port,
                fingerprint,
                key_type,
            } => {
                map.serialize_entry("host", host)?;
                map.serialize_entry("port", port)?;
                map.serialize_entry("fingerprint", fingerprint)?;
                map.serialize_entry("keyType", key_type)?;
            }
            Self::HostKeyMismatch {
                host,
                port,
                fingerprint,
                stored_fingerprint,
            } => {
                map.serialize_entry("host", host)?;
                map.serialize_entry("port", port)?;
                map.serialize_entry("fingerprint", fingerprint)?;
                map.serialize_entry("storedFingerprint", stored_fingerprint)?;
            }
            Self::Other { .. } | Self::NotConnected { .. } => {}
        }
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_kind_and_message() {
        let v = serde_json::to_value(AppError::other("磁盘已满")).unwrap();
        assert_eq!(v["kind"], "other");
        assert_eq!(v["message"], "磁盘已满");
    }

    #[test]
    fn serializes_host_key_unknown_fields() {
        let v = serde_json::to_value(AppError::HostKeyUnknown {
            host: "example.com".into(),
            port: 22,
            fingerprint: "SHA256:abc".into(),
            key_type: "ssh-ed25519".into(),
        })
        .unwrap();
        assert_eq!(v["kind"], "hostKeyUnknown");
        assert_eq!(v["host"], "example.com");
        assert_eq!(v["port"], 22);
        assert_eq!(v["fingerprint"], "SHA256:abc");
        assert_eq!(v["keyType"], "ssh-ed25519");
        assert!(v["message"].as_str().unwrap().contains("example.com"));
    }

    #[test]
    fn string_errors_fold_into_other() {
        let e: AppError = format!("第 {} 行", 3).into();
        assert_eq!(e.kind(), "other");
        assert_eq!(e.to_string(), "第 3 行");
    }
}
