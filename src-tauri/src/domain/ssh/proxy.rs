//! SOCKS5 前置代理：把「连到目标」换成「连到代理，再让代理连目标」。
//!
//! 只实现无认证的 CONNECT（RFC 1928），够覆盖自己搭的 `ssh -D`、
//! `gost`、clash 一类代理；需要用户名密码的场景暂不支持，会给出明确提示。

use std::net::IpAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::config::CONNECT_TIMEOUT;
use crate::error::{AppError, AppResult};

const VERSION: u8 = 0x05;
const METHOD_NO_AUTH: u8 = 0x00;
const METHOD_NONE_ACCEPTABLE: u8 = 0xFF;
const CMD_CONNECT: u8 = 0x01;
const ATYP_IPV4: u8 = 0x01;
const ATYP_DOMAIN: u8 = 0x03;
const ATYP_IPV6: u8 = 0x04;

fn io_err(e: std::io::Error) -> AppError {
    AppError::other(format!("SOCKS5 代理通信失败：{e}"))
}

/// 连到 SOCKS5 代理并完成 CONNECT 握手，返回可直接承载 SSH 的 TCP 流。
pub(crate) async fn socks5_stream(
    proxy_host: &str,
    proxy_port: u16,
    host: &str,
    port: u16,
) -> AppResult<TcpStream> {
    let proxy_host = proxy_host.trim();
    if proxy_host.is_empty() {
        return Err("SOCKS5 代理地址不能为空".into());
    }

    let connect = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((proxy_host, proxy_port)),
    )
    .await
    .map_err(|_| {
        AppError::other(format!(
            "连接 SOCKS5 代理 {proxy_host}:{proxy_port} 超时（{} 秒）",
            CONNECT_TIMEOUT.as_secs()
        ))
    })?;
    let mut stream = connect.map_err(|e| {
        AppError::other(format!(
            "连接 SOCKS5 代理 {proxy_host}:{proxy_port} 失败：{e}"
        ))
    })?;

    // 只提供「无认证」这一种方式
    stream
        .write_all(&[VERSION, 0x01, METHOD_NO_AUTH])
        .await
        .map_err(io_err)?;
    let mut method = [0u8; 2];
    stream.read_exact(&mut method).await.map_err(io_err)?;
    if method[0] != VERSION || method[1] == METHOD_NONE_ACCEPTABLE {
        return Err("SOCKS5 代理不接受无认证方式（暂不支持带用户名密码的代理）".into());
    }

    let mut request = Vec::with_capacity(32);
    request.extend_from_slice(&[VERSION, CMD_CONNECT, 0x00]);
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            request.push(ATYP_IPV4);
            request.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            request.push(ATYP_IPV6);
            request.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            let name = host.as_bytes();
            let len = u8::try_from(name.len())
                .map_err(|_| AppError::other("主机名超过 255 字节，SOCKS5 装不下"))?;
            request.push(ATYP_DOMAIN);
            request.push(len);
            request.extend_from_slice(name);
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&request).await.map_err(io_err)?;

    let mut reply = [0u8; 4];
    stream.read_exact(&mut reply).await.map_err(io_err)?;
    if reply[0] != VERSION {
        return Err("SOCKS5 代理应答版本不对".into());
    }
    if reply[1] != 0x00 {
        return Err(AppError::other(format!(
            "SOCKS5 代理拒绝了到 {host}:{port} 的连接：{}",
            reason(reply[1])
        )));
    }

    // 应答里带着代理侧的绑定地址，长度随 atyp 变，读掉才能继续用这条流
    match reply[3] {
        ATYP_IPV4 => {
            let mut skip = [0u8; 4];
            stream.read_exact(&mut skip).await.map_err(io_err)?;
        }
        ATYP_IPV6 => {
            let mut skip = [0u8; 16];
            stream.read_exact(&mut skip).await.map_err(io_err)?;
        }
        ATYP_DOMAIN => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await.map_err(io_err)?;
            let mut skip = vec![0u8; usize::from(len[0])];
            stream.read_exact(&mut skip).await.map_err(io_err)?;
        }
        _ => return Err("SOCKS5 代理返回了未知的地址类型".into()),
    }
    let mut bound_port = [0u8; 2];
    stream.read_exact(&mut bound_port).await.map_err(io_err)?;

    Ok(stream)
}

/// 把 SOCKS5 的失败码翻成人话，前端不用再对照 RFC。
fn reason(code: u8) -> &'static str {
    match code {
        0x01 => "代理内部故障",
        0x02 => "代理规则不允许",
        0x03 => "网络不可达",
        0x04 => "主机不可达",
        0x05 => "目标拒绝连接",
        0x06 => "TTL 过期",
        0x07 => "代理不支持该命令",
        0x08 => "代理不支持该地址类型",
        _ => "未知原因",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// 起一个假 SOCKS5 服务端，逐字节核对客户端发的报文，再回一个成功应答。
    #[tokio::test]
    async fn socks5_connect_handshake() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("起监听失败");
        let addr = listener.local_addr().expect("取本地端口失败");

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept 失败");

            let mut greet = [0u8; 3];
            sock.read_exact(&mut greet).await.expect("读问候失败");
            assert_eq!(greet, [VERSION, 0x01, METHOD_NO_AUTH]);
            sock.write_all(&[VERSION, METHOD_NO_AUTH])
                .await
                .expect("回问候失败");

            let mut head = [0u8; 4];
            sock.read_exact(&mut head).await.expect("读请求头失败");
            assert_eq!(head, [VERSION, CMD_CONNECT, 0x00, ATYP_DOMAIN]);

            let mut len = [0u8; 1];
            sock.read_exact(&mut len).await.expect("读域名长度失败");
            let mut name = vec![0u8; usize::from(len[0])];
            sock.read_exact(&mut name).await.expect("读域名失败");
            assert_eq!(name, b"example.com");

            let mut port = [0u8; 2];
            sock.read_exact(&mut port).await.expect("读端口失败");
            assert_eq!(u16::from_be_bytes(port), 443);

            sock.write_all(&[VERSION, 0x00, 0x00, ATYP_IPV4, 127, 0, 0, 1, 0x1F, 0x90])
                .await
                .expect("回应答失败");

            // 让连接多活一会儿，别在客户端读完应答前就 EOF
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        });

        let result = socks5_stream("127.0.0.1", addr.port(), "example.com", 443).await;
        assert!(result.is_ok(), "握手应成功：{:?}", result.as_ref().err());
        server.await.expect("服务端断言失败");
    }
}
