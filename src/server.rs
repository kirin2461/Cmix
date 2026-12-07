//! Минимальный HTTP-сервер веб-демо (без внешних зависимостей).
//!
//! Контракт (SPEC §17):
//! - `GET /`            → страница демо (встроена в бинарь через include_str!)
//! - `POST /api/compress` тело = сырые байты → JSON со размером сжатия
//! - `POST /api/solid`    JSON `{"files":[{"name":..,"b64":..}],"solid":bool}`
//! - `GET /api/health`  → `{"ok":true}`
//!
//! Инварианты: тело ≤ `MAX_BODY`; ни один путь не пишет на диск; ответ всегда
//! валидный JSON даже при ошибке; неизвестный маршрут → 404, превышение размера → 413.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use crate::cm;
use crate::config::Config;
use crate::format;

pub const MAX_BODY: usize = 8 << 20;
const MAX_FILES: usize = 64;

pub fn serve(addr: &str) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    println!("демо: http://{addr}/");
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                std::thread::spawn(move || {
                    if let Err(e) = handle(s) {
                        eprintln!("соединение: {e}");
                    }
                });
            }
            Err(e) => eprintln!("accept: {e}"),
        }
    }
    Ok(())
}

fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn respond(s: &mut TcpStream, code: u16, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes())?;
    s.write_all(body)?;
    s.flush()
}

fn err_json(code: u16, msg: &str, s: &mut TcpStream) -> std::io::Result<()> {
    let body = format!("{{\"error\":\"{}\"}}", json_escape(msg));
    respond(s, code, "application/json; charset=utf-8", body.as_bytes())
}

fn handle(mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(120)))?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(120)))?;
    let mut reader = BufReader::new(stream.try_clone()?);

    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(());
    }
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return err_json(400, "плохая строка запроса", &mut stream);
    };
    let method = method.to_string();
    let path = path.split('?').next().unwrap_or("/").to_string();

    let mut content_length = 0usize;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            content_length = v.trim().parse().unwrap_or(0);
        }
    }
    if content_length > MAX_BODY {
        // Тело дочитываем и выбрасываем: иначе клиент получает RST вместо
        // внятного 413 (поймано при проверке демо: ConnectionResetError).
        let mut left = content_length.min(64 << 20);
        while left > 0 {
            let mut chunk = vec![0u8; left.min(64 << 10)];
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => left -= n,
                Err(_) => break,
            }
        }
        return err_json(413, "тело больше 8 МиБ", &mut stream);
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            respond(&mut stream, 200, "text/html; charset=utf-8", INDEX.as_bytes())
        }
        ("GET", "/api/health") => {
            respond(&mut stream, 200, "application/json", b"{\"ok\":true}")
        }
        ("POST", "/api/compress") => compress(&mut stream, &body),
        ("POST", "/api/solid") => solid(&mut stream, &body),
        ("GET", _) | ("POST", _) => err_json(404, "нет такого маршрута", &mut stream),
        _ => err_json(405, "метод не поддерживается", &mut stream),
    }
}

fn compress(stream: &mut TcpStream, body: &[u8]) -> std::io::Result<()> {
    let t0 = std::time::Instant::now();
    let c = cm::compress(body, Config::default());
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let back = match cm::decompress(&c, Config::default()) {
        Ok(v) if v == body => true,
        _ => false,
    };
    let ratio = if body.is_empty() { 0.0 } else { c.len() as f64 / body.len() as f64 };
    let bpb = if body.is_empty() { 0.0 } else { c.len() as f64 * 8.0 / body.len() as f64 };
    let out = format!(
        "{{\"raw\":{},\"cm\":{},\"ratio\":{:.6},\"bpb\":{:.4},\"ms\":{:.1},\"roundtrip\":{},\
         \"kibs\":{:.0}}}",
        body.len(),
        c.len(),
        ratio,
        bpb,
        ms,
        back,
        body.len() as f64 / 1024.0 / (ms / 1000.0).max(1e-6)
    );
    respond(stream, 200, "application/json; charset=utf-8", out.as_bytes())
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut buf = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for ch in s.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            buf.push((acc >> bits) as u8);
        }
    }
    Some(buf)
}

/// Вытащить из тела JSON список файлов. Разбор намеренно тупой и строгий:
/// демо не должно быть новым источником уязвимостей.
fn parse_files(body: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let text = std::str::from_utf8(body).ok()?;
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("\"b64\"") {
        // терпим пробелы: "b64":"…" и "b64": "…" — оба валидный JSON
        let tail = &rest[i + 5..];
        let colon = tail.find(':')?;
        let after_quote = &tail[colon + 1..];
        let start = after_quote.find('"')?;
        let after = &after_quote[start + 1..];
        let end = after.find('"')?;
        let data = b64_decode(&after[..end])?;
        // имя ищем назад от найденной позиции
        let before = &rest[..i];
        let name = before
            .rfind("\"name\"")
            .and_then(|j| {
                let t = &before[j + 6..];
                let c = t.find(':')?;
                let q = t[c + 1..].find('"')?;
                let t2 = &t[c + 1 + q + 1..];
                let e = t2.find('"')?;
                Some(t2[..e].to_string())
            })
            .unwrap_or_else(|| format!("file{}", out.len()));
        out.push((name, data));
        if out.len() > MAX_FILES {
            return None;
        }
        rest = &after[end..];
    }
    Some(out)
}

fn solid(stream: &mut TcpStream, body: &[u8]) -> std::io::Result<()> {
    let Some(files) = parse_files(body) else {
        return err_json(400, "ожидался JSON с полем files[].b64", stream);
    };
    if files.is_empty() {
        return err_json(400, "пустой список файлов", stream);
    }
    let cfg = Config::default();
    let plain = match format::build_with(&files, cfg, false) {
        Ok(v) => v,
        Err(e) => return err_json(400, &format!("{e}"), stream),
    };
    let solid = match format::build_with(&files, cfg, true) {
        Ok(v) => v,
        Err(e) => return err_json(400, &format!("{e}"), stream),
    };
    // проверка целостности: распаковать оба архива
    let mut ok = true;
    for r in [&plain, &solid] {
        match format::Archive::open(&r.arch).and_then(|a| a.extract_all()) {
            Ok(all) => {
                for (e, d) in all {
                    if e.is_dir {
                        continue;
                    }
                    match files.iter().find(|(p, _)| p == &e.path) {
                        Some((_, orig)) if &d == orig => {}
                        _ => ok = false,
                    }
                }
            }
            Err(_) => ok = false,
        }
    }
    let out = format!(
        "{{\"files\":{},\"raw\":{},\"plain\":{},\"solid\":{},\"gain\":{:.4},\"roundtrip\":{}}}",
        files.len(),
        plain.raw_total,
        plain.arch.len(),
        solid.arch.len(),
        if plain.arch.is_empty() { 0.0 } else { plain.arch.len() as f64 / solid.arch.len() as f64 },
        ok
    );
    respond(stream, 200, "application/json; charset=utf-8", out.as_bytes())
}

/// Страница демо встроена в бинарь: сервер самодостаточен, а превью в песочнице
/// не тянет внешние ресурсы (стили и скрипты инлайн, никаких CDN).
pub const INDEX: &str = include_str!("../web/index.html");

#[allow(dead_code)]
fn _unused(_: Arc<()>) {}
