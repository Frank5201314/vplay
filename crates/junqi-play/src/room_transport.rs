//! The desktop relay is local-only. The LAN listener carries only its own room.
use junqi_core::RuleError;
use junqi_play::{
    room::{LanRoom, RoomInvite},
    VisualLayout, VplayBoard,
};
use rand::{rngs::OsRng, RngCore};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const PAGE: &str = include_str!("../../../vplay/web/room.html");
const SCRIPT: &str = include_str!("../../../vplay/web/room.js");
const ROOM_STYLE: &str = include_str!("../../../vplay/web/room.css");
const MAIN_STYLE: &str = include_str!("../../../vplay/web/style.css");
const BOARD: &str = include_str!("../../../vplay/web/player-board.js");
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_BODY: usize = 8 * 1024;
const MAX_RESPONSE: usize = 2 * 1024 * 1024;

pub fn local_asset(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/room.js" => Some(("application/javascript; charset=utf-8", SCRIPT)),
        "/room.css" => Some(("text/css; charset=utf-8", ROOM_STYLE)),
        _ => None,
    }
}

pub struct RoomHost {
    board: VplayBoard,
    layout: VisualLayout,
    current: Option<HostedRoom>,
}

struct HostedRoom {
    address: SocketAddrV4,
    invites: Vec<RoomInvite>,
    stop: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}

impl Drop for HostedRoom {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // The listener takes at most one bounded request at a time. Let it
        // drop its game and cancel analysis off the local UI's request thread.
    }
}

impl HostedRoom {
    fn summary(&self) -> Value {
        let address = format!("http://{}", self.address);
        let links = self
            .invites
            .iter()
            .map(|invite| {
                json!({
                    "link": format!("{address}/#{}", invite.key),
                    "seats": invite.seats,
                })
            })
            .collect::<Vec<_>>();
        json!({"address": address, "invites": links})
    }
}

fn invalid(message: impl Into<String>) -> RuleError {
    RuleError::Invalid(message.into())
}

impl RoomHost {
    pub fn new(board: VplayBoard, layout: VisualLayout) -> Self {
        Self {
            board,
            layout,
            current: None,
        }
    }

    pub fn dispatch(&mut self, request: Value) -> Result<Value, RuleError> {
        if self
            .current
            .as_ref()
            .is_some_and(|room| room.worker.is_finished())
        {
            self.current = None;
        }
        match request["op"].as_str() {
            Some("host") => {
                if request["accepted"] != true {
                    return Err(invalid("请在创建房间时选定明牌练习配置"));
                }
                if self.current.is_some() {
                    return Err(invalid("已有联机房间，请先关闭它"));
                }
                let listen = match request["listen"].as_str().unwrap_or_default().trim() {
                    "" => suggested_address(),
                    address => address
                        .parse::<Ipv4Addr>()
                        .map_err(|_| invalid("请输入本机的局域网 IPv4 地址"))?,
                };
                if !private_address(listen) {
                    return Err(invalid("请选择本机局域网、授权组网或环回 IPv4 地址"));
                }
                let count = request["players"]
                    .as_u64()
                    .and_then(|p| u8::try_from(p).ok())
                    .ok_or_else(|| invalid("请选择联机人数"))?;
                let listener = TcpListener::bind(SocketAddrV4::new(listen, 0))
                    .map_err(|error| invalid(format!("无法监听所选本机地址：{error}")))?;
                let SocketAddr::V4(address) =
                    listener.local_addr().map_err(|e| invalid(e.to_string()))?
                else {
                    return Err(invalid("联机房间需要 IPv4 地址"));
                };
                listener
                    .set_nonblocking(true)
                    .map_err(|e| invalid(e.to_string()))?;
                let mut room = LanRoom::new(
                    self.board.clone(),
                    self.layout.clone(),
                    count,
                    OsRng.next_u64(),
                )?;
                let invites = room.invites();
                let stop = Arc::new(AtomicBool::new(false));
                let shutdown = Arc::clone(&stop);
                let worker = thread::Builder::new()
                    .name("vplay-lan-room".into())
                    .spawn(move || {
                        while !shutdown.load(Ordering::Acquire) {
                            match listener.accept() {
                                Ok((mut stream, _)) => {
                                    let _ = serve(&mut stream, address, &mut room);
                                }
                                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                                    thread::sleep(Duration::from_millis(15));
                                }
                                Err(_) => break,
                            }
                        }
                    })
                    .map_err(|error| invalid(format!("无法启动房间服务：{error}")))?;
                let room = HostedRoom {
                    address,
                    invites,
                    stop,
                    worker,
                };
                let result = room.summary();
                self.current = Some(room);
                Ok(result)
            }
            Some("host_state") => Ok(self
                .current
                .as_ref()
                .map_or(Value::Null, HostedRoom::summary)),
            Some("close") => {
                self.current = None;
                Ok(Value::Null)
            }
            Some("relay") => relay(&request),
            _ => Err(invalid("未知联机操作")),
        }
    }
}

fn suggested_address() -> Ipv4Addr {
    let address = UdpSocket::bind("0.0.0.0:0").and_then(|socket| {
        // A UDP connect selects an interface using the route table without sending packets.
        socket.connect("192.0.2.1:9")?;
        socket.local_addr()
    });
    match address {
        Ok(SocketAddr::V4(address)) if private_address(*address.ip()) => *address.ip(),
        _ => std::env::var("VPLAY_DESKTOP_LAN_IPV4")
            .ok()
            .and_then(|value| value.parse::<Ipv4Addr>().ok())
            .filter(Ipv4Addr::is_private)
            .filter(|address| TcpListener::bind(SocketAddrV4::new(*address, 0)).is_ok())
            .unwrap_or(Ipv4Addr::LOCALHOST),
    }
}

fn private_address(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || (first == 100 && (64..=127).contains(&second))
}

fn relay_address(value: &Value) -> Result<SocketAddrV4, RuleError> {
    let text = value.as_str().unwrap_or_default().trim();
    text.strip_prefix("http://")
        .unwrap_or(text)
        .trim_end_matches('/')
        .parse::<SocketAddrV4>()
        .ok()
        .filter(|address| address.port() > 0 && private_address(*address.ip()))
        .ok_or_else(|| invalid("房间地址须为本机或授权组网的数字 IPv4 和端口"))
}

fn valid_key(key: &str) -> bool {
    key.len() == 48 && key.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn relay(request: &Value) -> Result<Value, RuleError> {
    let address = relay_address(&request["address"])?;
    let key = request["key"]
        .as_str()
        .filter(|key| valid_key(key))
        .ok_or_else(|| invalid("邀请凭证格式无效"))?;
    let packet =
        serde_json::to_vec(&request["command"]).map_err(|error| invalid(error.to_string()))?;
    if packet.len() > MAX_BODY {
        return Err(invalid("联机请求过大"));
    }
    let mut stream = TcpStream::connect_timeout(&SocketAddr::V4(address), Duration::from_secs(2))
        .map_err(|_| invalid("无法连接房间，请核对组网地址和房主状态"))?;
    stream
        .set_write_timeout(Some(REQUEST_TIMEOUT))
        .map_err(|e| invalid(e.to_string()))?;
    write!(stream, "POST /api/room HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nX-VPlay-Room-Key: {key}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", packet.len())
        .and_then(|_| stream.write_all(&packet)).map_err(|_| invalid("向房间发送请求失败"))?;
    let mut response = Vec::new();
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let mut chunk = [0u8; 8192];
    loop {
        let count = read_bounded(&mut stream, &mut chunk, deadline)
            .map_err(|_| invalid("读取房间结果超时或连接失败"))?;
        if count == 0 {
            break;
        }
        if response.len() + count > MAX_RESPONSE {
            return Err(invalid("房间结果超出大小限制"));
        }
        response.extend_from_slice(&chunk[..count]);
    }
    let body = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .and_then(|header| response.get(header + 4..))
        .ok_or_else(|| invalid("房间响应格式错误"))?;
    let mut delivery: Value =
        serde_json::from_slice(body).map_err(|_| invalid("远端未返回 V-Play 联机房间结果"))?;
    if delivery["room_protocol"] != 1 {
        return Err(invalid("远端联机房间协议不兼容"));
    }
    if let Some(error) = delivery["error"].as_str() {
        return Err(invalid(error));
    }
    let result = delivery
        .get_mut("result")
        .ok_or_else(|| invalid("房间结果缺失"))?;
    Ok(result.take())
}

fn read_bounded(stream: &mut TcpStream, bytes: &mut [u8], deadline: Instant) -> io::Result<usize> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    stream.set_read_timeout(Some(remaining))?;
    stream.read(bytes)
}

fn send(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) -> io::Result<()> {
    stream.set_write_timeout(Some(REQUEST_TIMEOUT))?;
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'\r\nConnection: close\r\n\r\n", body.len())?;
    stream.write_all(body.as_bytes())
}

fn room_reply(stream: &mut TcpStream, result: Result<Value, RuleError>) -> io::Result<()> {
    let (status, packet) = match result {
        Ok(result) => ("200 OK", json!({"room_protocol":1,"result":result})),
        Err(error) => (
            "400 Bad Request",
            json!({"room_protocol":1,"error":error.to_string()}),
        ),
    };
    send(
        stream,
        status,
        "application/json; charset=utf-8",
        &packet.to_string(),
    )
}

fn serve(stream: &mut TcpStream, address: SocketAddrV4, room: &mut LanRoom) -> io::Result<()> {
    const MAX_HEAD: usize = 8192;
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 2048];
    let offset = loop {
        let count = read_bounded(stream, &mut chunk, deadline)?;
        if count == 0 {
            return Ok(());
        }
        bytes.extend_from_slice(&chunk[..count]);
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            if end > MAX_HEAD {
                return room_reply(stream, Err(invalid("联机请求头过大")));
            }
            break end + 4;
        }
        if bytes.len() > MAX_HEAD {
            return room_reply(stream, Err(invalid("联机请求头过大")));
        }
    };
    let raw = std::str::from_utf8(&bytes[..offset]).map_err(io::Error::other)?;
    let mut lines = raw.trim_end_matches("\r\n").split("\r\n");
    let parts = lines
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>();
    let [method, path, "HTTP/1.1"] = parts.as_slice() else {
        return room_reply(stream, Err(invalid("联机请求格式无效")));
    };
    let mut headers = HashMap::new();
    for header in lines {
        let Some((name, value)) = header.split_once(':') else {
            return room_reply(stream, Err(invalid("联机请求头格式无效")));
        };
        if headers
            .insert(name.to_ascii_lowercase(), value.trim().to_owned())
            .is_some()
        {
            return room_reply(stream, Err(invalid("联机请求头重复")));
        }
    }
    let host = address.to_string();
    let origin = format!("http://{host}");
    if headers.get("host") != Some(&host)
        || headers.get("origin").is_some_and(|value| value != &origin)
        || headers.contains_key("transfer-encoding")
    {
        return send(stream, "403 Forbidden", "text/plain", "Room origin only");
    }
    if *method == "GET" {
        let asset = match *path {
            "/" => Some(("text/html; charset=utf-8", PAGE)),
            "/style.css" => Some(("text/css; charset=utf-8", MAIN_STYLE)),
            "/player-board.js" => Some(("application/javascript; charset=utf-8", BOARD)),
            path => local_asset(path),
        };
        return match asset {
            Some((kind, content)) => send(stream, "200 OK", kind, content),
            None => send(stream, "404 Not Found", "text/plain", "Not found"),
        };
    }
    if *method != "POST" || *path != "/api/room" {
        return send(stream, "404 Not Found", "text/plain", "Not found");
    }
    if !headers
        .get("content-type")
        .is_some_and(|h| h.starts_with("application/json"))
    {
        return room_reply(stream, Err(invalid("联机请求需要 JSON")));
    }
    let Some(key) = headers.get("x-vplay-room-key").filter(|key| valid_key(key)) else {
        return room_reply(stream, Err(invalid("房间凭证无效")));
    };
    let Some(length) = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|&length| length <= MAX_BODY)
    else {
        return room_reply(stream, Err(invalid("联机请求大小无效")));
    };
    while bytes.len() < offset + length {
        let count = read_bounded(stream, &mut chunk, deadline)?;
        if count == 0 {
            return room_reply(stream, Err(invalid("联机请求未完整发送")));
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    let result = serde_json::from_slice(&bytes[offset..offset + length])
        .map_err(|error| invalid(error.to_string()))
        .and_then(|request| room.dispatch(key, request));
    room_reply(stream, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_relay_stays_on_explicit_private_addresses() {
        for allowed in [
            "http://127.0.0.1:1900",
            "192.168.4.120:65535",
            "100.124.5.1:443",
        ] {
            assert!(relay_address(&json!(allowed)).is_ok(), "{allowed}");
        }
        for invalid in [
            "http://99.1.1.0:33",
            "http://x.test:8080",
            "http://127.0.0.1:8080/api",
            "0.0.0.0:1234",
            "127.0.0.1:0",
            "127.0.0.1:80@192.168.0.2:33",
        ] {
            assert!(relay_address(&json!(invalid)).is_err(), "{invalid}");
        }
    }
}
