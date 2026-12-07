//! Контракт веб-демо (SPEC §17): HTTP-сервер как чёрный ящик.
//!
//! Тест поднимает сервер на свободном порту в потоке и говорит с ним сокетом —
//! ровно так же, как это делает браузер.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};

use cmix_lite::config::Config;
use cmix_lite::cm;

fn start() -> u16 {
    // порт 0 → ОС выдаёт свободный; узнаём его и освобождаем для сервера
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        l.local_addr().expect("addr").port()
    };
    std::thread::spawn(move || {
        let _ = cmix_lite::server::serve(&format!("127.0.0.1:{port}"));
    });
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return port;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("сервер не поднялся на порту {port}");
}

fn request(port: u16, head: &str, body: &[u8]) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.write_all(head.as_bytes()).expect("head");
    s.write_all(body).expect("body");
    s.flush().expect("flush");
    // половина закрытия обязательна: иначе сервер ждёт тело, а мы ждём ответ
    let _ = s.shutdown(Shutdown::Write);
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).expect("read");
    let text = String::from_utf8_lossy(&raw).to_string();
    let code = text
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (code, body)
}

// oracle:     SPEC §17 — маршруты и их коды (200/400/404/413)
// invariant:  /api/compress возвращает JSON с теми же числами, что кодек считает локально
// negative:   неизвестный маршрут, пустой JSON для /api/solid
// mutation:   server_compress_reports_wrong_size, server_404_becomes_200
#[test]
fn server_routes_and_compress_matches_codec() {
    let port = start();

    let (code, body) = request(port, "GET /api/health HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(code, 200);
    assert!(body.contains("\"ok\":true"), "{body}");

    let (code, body) = request(port, "GET / HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(code, 200);
    assert!(body.contains("<html"), "страница демо обязана отдаваться");

    // сжатие: размер обязан совпасть с локальным вызовом кодека (оракул — сам кодек)
    let data = std::fs::read("tests/corpus/text.txt").expect("корпус");
    let expect = cm::compress(&data, Config::default()).len();
    let head = format!(
        "POST /api/compress HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n",
        data.len()
    );
    let (code, body) = request(port, &head, &data);
    assert_eq!(code, 200);
    assert!(body.contains(&format!("\"cm\":{expect}")), "ожидали cm={expect}: {body}");
    assert!(body.contains("\"roundtrip\":true"), "roundtrip обязан быть true: {body}");

    // negative: неизвестный маршрут
    let (code, _) = request(port, "GET /nope HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(code, 404, "неизвестный маршрут обязан давать 404");

    // negative: пустой список файлов для solid
    let (code, body) = request(
        port,
        "POST /api/solid HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\n",
        b"{}",
    );
    assert_eq!(code, 400, "{body}");
    assert!(body.contains("error"), "ошибка обязана быть JSON: {body}");

    // negative: слишком большое тело объявлено в заголовке
    let (code, body) = request(
        port,
        "POST /api/compress HTTP/1.1\r\nHost: x\r\nContent-Length: 999999999\r\n\r\n",
        b"",
    );
    assert_eq!(code, 413, "объявленное тело > 8 МиБ обязано отвергаться: {body}");
}

// oracle:     SPEC §17 — демо обязано быть самодостаточным (CSS/JS инлайн)
// invariant:  в HTML нет внешних ссылок (cdn/http), иначе превью в песочнице ломается
// negative:   n/a
// mutation:   demo_page_pulls_external_css
#[test]
fn demo_page_is_self_contained() {
    let html = cmix_lite::server::INDEX;
    assert!(html.contains("<style>"), "стили обязаны быть инлайн");
    assert!(html.contains("<script>"), "скрипт обязан быть инлайн");
    for bad in ["src=\"http", "href=\"http", "//cdn", "fonts.googleapis"] {
        assert!(!html.contains(bad), "внешний ресурс {bad} сломает превью в песочнице");
    }
    assert!(html.contains("/api/compress") && html.contains("/api/solid"));
}
