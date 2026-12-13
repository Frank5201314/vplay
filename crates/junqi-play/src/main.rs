mod room_transport;
use junqi_play::{App, VisualLayout, VplayBoard};
use rand::RngCore;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    time::Duration,
};

const HTML: &str = include_str!("../../../vplay/web/index.html");
const CSS: &str = include_str!("../../../vplay/web/style.css");
const RENDER: &str = include_str!("../../../vplay/web/render.js");
const PLAYER: &str = include_str!("../../../vplay/web/player-board.js");
const JS: &str = include_str!("../../../vplay/web/app.js");
const ANALYSIS: &str = include_str!("../../../vplay/web/analysis.js");
const LIVE: &str = include_str!("../../../vplay/web/live.js");
const DARK: &str = include_str!("../../../vplay/web/dark.js");
const EVALUATION: &str = include_str!("../../../vplay/web/evaluation.js");
fn response(stream: &mut TcpStream, status: u16, kind: &str, body: &str) -> std::io::Result<()> {
    let text = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    write!(stream,"HTTP/1.1 {status} {text}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self' https: http://127.0.0.1:* http://localhost:* http://[::1]:*; img-src 'self' data:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'\r\nConnection: close\r\n\r\n",body.len())?;
    stream.write_all(body.as_bytes())
}
fn handle(
    stream: &mut TcpStream,
    app: &mut App,
    token: &str,
    host: &str,
    rooms: &mut room_transport::RoomHost,
) -> Result<(), Box<dyn std::error::Error>> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut bytes = Vec::new();
    let split = loop {
        let mut chunk = [0; 4096];
        let count = stream.read(&mut chunk)?;
        if count == 0 {
            return Ok(());
        }
        bytes.extend_from_slice(&chunk[..count]);
        if let Some(i) = bytes.windows(4).position(|x| x == b"\r\n\r\n") {
            break i + 4;
        }
        if bytes.len() > 16_384 {
            return Ok(response(stream, 400, "text/plain", "Headers too large")?);
        }
    };
    if split > 16_384 {
        return Ok(response(stream, 400, "text/plain", "Headers too large")?);
    }
    let header = std::str::from_utf8(&bytes[..split])?;
    let mut lines = header.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut request = first.split_whitespace();
    let method = request.next().unwrap_or("").to_string();
    let path = request.next().unwrap_or("").to_string();
    let mut headers = std::collections::HashMap::new();
    for line in lines.filter(|l| !l.is_empty()) {
        let (k, v) = line.split_once(':').ok_or("invalid header")?;
        if headers
            .insert(k.to_ascii_lowercase(), v.trim().to_string())
            .is_some()
        {
            return Ok(response(stream, 400, "text/plain", "Duplicate header")?);
        }
    }
    let origin = format!("http://{host}");
    if headers.get("host").map(String::as_str) != Some(host)
        || headers.get("origin").is_some_and(|s| s != &origin)
        || headers.contains_key("transfer-encoding")
    {
        return Ok(response(stream, 403, "text/plain", "Local origin only")?);
    }
    if method == "GET" && path == "/" {
        return Ok(response(
            stream,
            200,
            "text/html; charset=utf-8",
            &HTML
                .replace("__TOKEN__", token)
                .replace("__VERSION__", env!("CARGO_PKG_VERSION")),
        )?);
    }
    if method == "GET" {
        let asset = match path.as_str() {
            "/style.css" => Some(("text/css; charset=utf-8", CSS)),
            "/render.js" => Some(("application/javascript; charset=utf-8", RENDER)),
            "/player-board.js" => Some(("application/javascript; charset=utf-8", PLAYER)),
            "/app.js" => Some(("application/javascript; charset=utf-8", JS)),
            "/analysis.js" => Some(("application/javascript; charset=utf-8", ANALYSIS)),
            "/live.js" => Some(("application/javascript; charset=utf-8", LIVE)),
            "/dark.js" => Some(("application/javascript; charset=utf-8", DARK)),
            "/evaluation.js" => Some(("application/javascript; charset=utf-8", EVALUATION)),
            _ => room_transport::local_asset(path.as_str()),
        };
        if let Some((kind, body)) = asset {
            return Ok(response(stream, 200, kind, body)?);
        }
    }
    if headers.get("x-vplay-token").map(String::as_str) != Some(token) {
        return Ok(response(
            stream,
            403,
            "text/plain",
            "Missing local session token",
        )?);
    }
    let result = if method == "GET" && path == "/api/state" {
        Ok(app.state().to_string())
    } else if method == "GET" && path == "/api/analysis" {
        Ok(app.analysis_status().to_string())
    } else if method == "GET" && path == "/api/evaluation" {
        app.evaluation().map(|result| result.to_string())
    } else if method == "GET" && path == "/api/analysis/fixtures" {
        Ok(junqi_play::analysis::fixtures().to_string())
    } else if method == "GET" && path == "/api/save" {
        app.save()
    } else if method == "POST" && matches!(path.as_str(), "/api/command" | "/api/lan-room") {
        if !headers
            .get("content-type")
            .is_some_and(|s| s.starts_with("application/json"))
        {
            return Ok(response(stream, 400, "text/plain", "JSON required")?);
        }
        let len: usize = headers
            .get("content-length")
            .ok_or("missing length")?
            .parse()?;
        if len > 4 * 1024 * 1024 {
            return Ok(response(stream, 400, "text/plain", "Body too large")?);
        }
        while bytes.len() < split + len {
            let mut chunk = [0; 8192];
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                return Ok(response(stream, 400, "text/plain", "Incomplete body")?);
            }
            bytes.extend_from_slice(&chunk[..n]);
        }
        match serde_json::from_slice(&bytes[split..split + len]) {
            Ok(v) if path == "/api/lan-room" => rooms.dispatch(v).map(|v| v.to_string()),
            Ok(v) => app.command(v).map(|v| v.to_string()),
            Err(e) => Err(junqi_core::RuleError::Invalid(e.to_string())),
        }
    } else {
        return Ok(response(stream, 404, "text/plain", "Not found")?);
    };
    match result {
        Ok(body) => response(stream, 200, "application/json; charset=utf-8", &body)?,
        Err(e) => response(
            stream,
            400,
            "application/json; charset=utf-8",
            &json!({"error":e.to_string()}).to_string(),
        )?,
    }
    Ok(())
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut board_path = std::env::current_exe()?
        .parent()
        .ok_or("missing executable directory")?
        .join("data/board.json");
    let mut port = 0u16;
    let mut layout_path = None;
    let mut open = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--board" => board_path = PathBuf::from(args.next().ok_or("--board requires path")?),
            "--layout" => {
                layout_path = Some(PathBuf::from(args.next().ok_or("--layout requires path")?))
            }
            "--port" => port = args.next().ok_or("--port requires number")?.parse()?,
            "--browser" => open = true,
            "--no-open" => open = false,
            "--help" => {
                println!("junqi-play [--board data/board.json] [--layout data/board-layout.json] [--port 0] [--browser | --no-open]");
                return Ok(());
            }
            _ => return Err(format!("unknown argument: {arg}").into()),
        }
    }
    let layout_path = layout_path.unwrap_or_else(|| {
        board_path
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .join("board-layout.json")
    });
    let board = VplayBoard::load(&board_path)?;
    let layout = VisualLayout::from_json(
        &std::fs::read_to_string(&layout_path)
            .map_err(|e| format!("无法加载显示配置{}：{e}", layout_path.display()))?,
    )?;
    let mut rooms = room_transport::RoomHost::new(board.clone(), layout.clone());
    let mut app = App::with_board_v3(board, layout)?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))?;
    let host = listener.local_addr()?.to_string();
    let url = format!("http://{host}/");
    let mut random = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut random);
    let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
    println!("PROCESS_ID={}\nV-Play {} | 棋盘 v3 · 129 个落点（含行营） · 全明限深分析\nLOCAL_URL={url}\n仅绑定127.0.0.1。关闭此窗口或按Ctrl+C退出；退出前请保存JSON。",std::process::id(), env!("CARGO_PKG_VERSION"));
    if open {
        #[cfg(windows)]
        {
            let edge = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap_or_default())
                .join("Microsoft/Edge/Application/msedge.exe");
            if edge.is_file() {
                std::process::Command::new(edge).arg(&url).spawn()?;
            } else {
                std::process::Command::new("rundll32.exe")
                    .args(["url.dll,FileProtocolHandler", &url])
                    .spawn()?;
            }
        }
        #[cfg(not(windows))]
        {
            println!("请用浏览器打开上述地址。");
        }
    }
    for incoming in listener.incoming() {
        match incoming {
            Ok(mut stream) => {
                if let Err(e) = handle(&mut stream, &mut app, &token, &host, &mut rooms) {
                    eprintln!("本机请求未完成：{e}");
                    let _ = response(&mut stream, 400, "text/plain", "Request rejected");
                }
            }
            Err(e) => eprintln!("本机连接失败：{e}"),
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("V-Play启动失败：{e}\n未生成替代棋盘。请检查data/board.json及文件权限。");
        std::process::exit(1);
    }
}
