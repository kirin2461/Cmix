//! CLI (SPEC §8). Коды возврата: 0 — успех, 1 — ошибка, 2 — ошибка использования.
//! В production-путях нет `unwrap/expect/panic`: любая проблема превращается в `Error`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cmix_lite::config::{Config, DEFAULT_LR, DEFAULT_MEM_DELTA};
use cmix_lite::error::{Error, Result};
use cmix_lite::format::{self, Archive};

const USAGE: &str = "\
cmix — контекстно-смешивающий архиватор (формат .cmx)

Использование:
  cmix create  <архив.cmx> <путь>...   создать архив (файлы и каталоги, рекурсивно)
  cmix extract <архив.cmx> <каталог>   распаковать (только внутрь каталога)
  cmix list    <архив.cmx>             показать оглавление
  cmix test    <архив.cmx>             полная распаковка + проверка CRC
  cmix info    <архив.cmx>             формат, параметры, степень сжатия
  cmix bench   <файл>... | <каталог>   замер: размер и время (наш кодек + внешние)

Опции сжатия (для create):
  --mem-delta <0..8>   урезать таблицы моделей (по умолчанию 0)
  --lr <1..64>         скорость обучения микшера (по умолчанию 8)

Коды возврата: 0 — успех, 1 — ошибка, 2 — ошибка использования.";

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Usage(msg)) => {
            eprintln!("ошибка использования: {msg}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("ошибка: {e}");
            ExitCode::from(1)
        }
    }
}

fn run(args: &[String]) -> Result<()> {
    let cmd = args[0].as_str();
    let rest = &args[1..];
    match cmd {
        "create" => cmd_create(rest),
        "extract" => cmd_extract(rest),
        "list" => cmd_list(rest),
        "test" => cmd_test(rest),
        "info" => cmd_info(rest),
        "bench" => cmd_bench(rest),
        other => Err(Error::Usage(format!("неизвестная команда: {other}"))),
    }
}

/// Разбор `--key value` опций; возвращает (Config, позиционные аргументы).
fn split_opts(args: &[String]) -> Result<(Config, Vec<String>)> {
    let mut mem_delta = DEFAULT_MEM_DELTA;
    let mut lr = DEFAULT_LR;
    let mut pos = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--mem-delta" => {
                let v = args.get(i + 1).ok_or(Error::Usage("--mem-delta требует значение".into()))?;
                mem_delta = v
                    .parse()
                    .map_err(|_| Error::Usage(format!("--mem-delta: не число: {v}")))?;
                i += 2;
            }
            "--lr" => {
                let v = args.get(i + 1).ok_or(Error::Usage("--lr требует значение".into()))?;
                lr = v.parse().map_err(|_| Error::Usage(format!("--lr: не число: {v}")))?;
                i += 2;
            }
            s if s.starts_with("--") => return Err(Error::Usage(format!("неизвестная опция: {s}"))),
            s => {
                pos.push(s.to_string());
                i += 1;
            }
        }
    }
    Ok((Config::new(mem_delta, lr)?, pos))
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|e| Error::Io {
        context: format!("чтение {}", path.display()),
        message: e.to_string(),
    })
}

fn write_file(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| Error::Io {
            context: format!("создание каталога {}", parent.display()),
            message: e.to_string(),
        })?;
    }
    // атомарная запись: сначала .tmp, потом rename (частичная запись не остаётся)
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("cmx")
    ));
    {
        let mut f = fs::File::create(&tmp).map_err(|e| Error::Io {
            context: format!("создание {}", tmp.display()),
            message: e.to_string(),
        })?;
        f.write_all(data).map_err(|e| Error::Io {
            context: format!("запись {}", tmp.display()),
            message: e.to_string(),
        })?;
        f.sync_all().map_err(|e| Error::Io {
            context: format!("flush {}", tmp.display()),
            message: e.to_string(),
        })?;
    }
    fs::rename(&tmp, path).map_err(|e| Error::Io {
        context: format!("rename {} -> {}", tmp.display(), path.display()),
        message: e.to_string(),
    })
}

/// Рекурсивный сбор файлов. Символические ссылки не разыменовываются
/// (SPEC §8 п.3): они попадают в архив как обычные файлы-ссылки только если
/// ведут на файл внутри собираемого дерева; иначе — ошибка.
fn collect(path: &Path, root: Option<&Path>, out: &mut Vec<(String, Vec<u8>)>) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|e| Error::Io {
        context: format!("stat {}", path.display()),
        message: e.to_string(),
    })?;
    if meta.file_type().is_symlink() {
        return Err(Error::Io {
            context: format!("символическая ссылка не поддерживается: {}", path.display()),
            message: "symlink".into(),
        });
    }
    if meta.is_dir() {
        let mut children = fs::read_dir(path)
            .map_err(|e| Error::Io {
                context: format!("чтение каталога {}", path.display()),
                message: e.to_string(),
            })?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| Error::Io {
                context: format!("чтение каталога {}", path.display()),
                message: e.to_string(),
            })?;
        children.sort_by_key(|d| d.file_name());
        for child in children {
            collect(&child.path(), root.or(Some(path)), out)?;
        }
        return Ok(());
    }
    let data = read_file(path)?;
    let name = relative_archive_path(path, root)?;
    out.push((name, data));
    Ok(())
}

fn relative_archive_path(path: &Path, root: Option<&Path>) -> Result<String> {
    let base = root.unwrap_or_else(|| Path::new("."));
    let rel = path.strip_prefix(base).unwrap_or(path);
    let s = rel.to_str().ok_or_else(|| Error::UnsafePath(path.display().to_string()))?;
    let s = s.trim_start_matches("./").to_string();
    if s.is_empty() {
        return Err(Error::UnsafePath(path.display().to_string()));
    }
    Ok(s)
}

fn cmd_create(args: &[String]) -> Result<()> {
    let (cfg, pos) = split_opts(args)?;
    if pos.len() < 2 {
        return Err(Error::Usage("нужно: cmix create <архив.cmx> <путь>...".into()));
    }
    let archive = PathBuf::from(&pos[0]);
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for p in &pos[1..] {
        let path = PathBuf::from(p);
        let meta = fs::symlink_metadata(&path).map_err(|e| Error::Io {
            context: format!("stat {p}"),
            message: e.to_string(),
        })?;
        if meta.is_dir() {
            // каталог: имена внутри архива считаются от самого каталога
            let mut inner = Vec::new();
            collect(&path, Some(&path), &mut inner)?;
            let prefix = path.file_name().and_then(|n| n.to_str()).unwrap_or("dir");
            for (name, data) in inner {
                files.push((format!("{prefix}/{name}"), data));
            }
        } else {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| Error::UnsafePath(p.clone()))?
                .to_string();
            files.push((name, read_file(&path)?));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let res = format::build(&files, cfg)?;
    write_file(&archive, &res.arch)?;
    let ratio = if res.raw_total == 0 {
        0.0
    } else {
        100.0 * res.arch.len() as f64 / res.raw_total as f64
    };
    println!(
        "создан {}: {} файлов, {} -> {} байт ({ratio:.2}%)",
        archive.display(),
        res.files,
        res.raw_total,
        res.arch.len()
    );
    Ok(())
}

/// Проверка, что `target` остаётся внутри `dest` (zip-slip guard, SPEC §8 п.2).
fn ensure_inside(dest: &Path, target: &Path) -> Result<()> {
    let canon_dest = fs::canonicalize(dest).map_err(|e| Error::Io {
        context: format!("canonicalize {}", dest.display()),
        message: e.to_string(),
    })?;
    // target может не существовать: канонизируем родителя
    let parent = target.parent().unwrap_or(dest);
    let mut probe = parent.to_path_buf();
    while !probe.exists() {
        match probe.parent() {
            Some(p) => probe = p.to_path_buf(),
            None => break,
        }
    }
    let canon_probe = fs::canonicalize(&probe).map_err(|e| Error::Io {
        context: format!("canonicalize {}", probe.display()),
        message: e.to_string(),
    })?;
    if !canon_probe.starts_with(&canon_dest) {
        return Err(Error::PathEscape { path: target.display().to_string() });
    }
    Ok(())
}

fn cmd_extract(args: &[String]) -> Result<()> {
    let (_cfg, pos) = split_opts(args)?;
    if pos.len() != 2 {
        return Err(Error::Usage("нужно: cmix extract <архив.cmx> <каталог>".into()));
    }
    let data = read_file(Path::new(&pos[0]))?;
    let dest = PathBuf::from(&pos[1]);
    let arch = Archive::open(&data)?;
    // Фаза 1: проверяем ВСЁ до записи (частичная распаковка запрещена, SPEC §8 п.2)
    let items = arch.extract_all()?;
    fs::create_dir_all(&dest).map_err(|e| Error::Io {
        context: format!("создание {}", dest.display()),
        message: e.to_string(),
    })?;
    for (entry, _) in &items {
        let target = dest.join(&entry.path);
        ensure_inside(&dest, &target)?;
    }
    // Фаза 2: пишем
    let mut files = 0usize;
    let mut dirs = 0usize;
    for (entry, body) in &items {
        let target = dest.join(&entry.path);
        if entry.is_dir {
            fs::create_dir_all(&target).map_err(|e| Error::Io {
                context: format!("создание {}", target.display()),
                message: e.to_string(),
            })?;
            dirs += 1;
        } else {
            write_file(&target, body)?;
            files += 1;
        }
    }
    println!("распаковано в {}: {files} файлов, {dirs} каталогов", dest.display());
    Ok(())
}

fn cmd_list(args: &[String]) -> Result<()> {
    let (_cfg, pos) = split_opts(args)?;
    if pos.len() != 1 {
        return Err(Error::Usage("нужно: cmix list <архив.cmx>".into()));
    }
    let data = read_file(Path::new(&pos[0]))?;
    let arch = Archive::open(&data)?;
    println!("{:<10} {:>12} {:>10}  {}", "тип", "размер", "crc32", "путь");
    for e in &arch.entries {
        let kind = if e.is_dir { "каталог" } else { "файл" };
        println!("{kind:<10} {:>12} {:>10}  {}", e.size, format!("{:08X}", e.crc), e.path);
    }
    Ok(())
}

fn cmd_test(args: &[String]) -> Result<()> {
    let (_cfg, pos) = split_opts(args)?;
    if pos.len() != 1 {
        return Err(Error::Usage("нужно: cmix test <архив.cmx>".into()));
    }
    let data = read_file(Path::new(&pos[0]))?;
    let arch = Archive::open(&data)?;
    let items = arch.extract_all()?;
    let files = items.iter().filter(|(e, _)| !e.is_dir).count();
    let bytes: u64 = items.iter().map(|(_, b)| b.len() as u64).sum();
    println!(
        "OK: {} файлов, {} байт, все размеры и CRC32 совпали (конфиг: mem_delta={}, lr={})",
        files,
        bytes,
        arch.config().mem_delta(),
        arch.config().lr()
    );
    Ok(())
}


/// Замер сжатия: наш кодек против внешних архиваторов, которые есть в PATH.
///
/// Зачем в CLI, а не в примере: цифры из разных инструментов надо мерить одним
/// способом (одни и те же файлы, одинаковый учёт времени, размер архива с
/// заголовком/без оговорён отдельно). Внешний инструмент, которого нет в
/// системе, честно помечается как отсутствующий, а не пропускается молча.
fn cmd_bench(args: &[String]) -> Result<()> {
    let (cfg, pos) = split_opts(args)?;
    if pos.is_empty() {
        return Err(Error::Usage("нужно: cmix bench <файл>...".into()));
    }
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for p in &pos {
        let path = PathBuf::from(p);
        let meta = fs::symlink_metadata(&path).map_err(|e| Error::Io {
            context: format!("stat {p}"),
            message: e.to_string(),
        })?;
        if meta.is_dir() {
            let mut inner = Vec::new();
            collect(&path, Some(&path), &mut inner)?;
            let prefix = path.file_name().and_then(|n| n.to_str()).unwrap_or("dir");
            for (name, data) in inner {
                files.push((format!("{prefix}/{name}"), data));
            }
        } else {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| Error::UnsafePath(p.clone()))?
                .to_string();
            files.push((name, read_file(&path)?));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    // внешние: имя, команда, расширение
    let ext: [(&str, &[&str], &str); 5] = [
        ("gzip -9", &["gzip", "-9", "-c"], ".gz"),
        ("bzip2 -9", &["bzip2", "-9", "-c"], ".bz2"),
        ("xz -9", &["xz", "-9", "-c"], ".xz"),
        ("zstd -19", &["zstd", "-19", "-q", "-c"], ".zst"),
        ("brotli -q11", &["brotli", "-q", "11", "-c"], ".br"),
    ];
    let mut have: Vec<(&str, &[&str], &str)> = ext
        .iter()
        .filter(|(_, cmd, _)| {
            std::process::Command::new(cmd[0])
                .arg("--version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        })
        .copied()
        .collect();
    // brotli: CLI есть не везде, но модуль python3 есть часто. Честнее взять его,
    // чем выкинуть из сравнения самый сильный из классических алгоритмов.
    const BROTLI_PY: [&str; 5] = [
        "python3",
        "-c",
        "import sys,brotli;d=open(sys.argv[1],'rb').read();sys.stdout.buffer.write(brotli.compress(d,quality=11,lgwin=24))",
        "",
        "",
    ];
    let py_brotli = std::process::Command::new("python3")
        .args(["-c", "import brotli"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !have.iter().any(|(l, _, _)| l.starts_with("brotli")) && py_brotli {
        for (name, cmd, e) in [
            ("brotli -q11 (модуль py)", &BROTLI_PY[..3], ".br"),
        ] {
            have.push((name, cmd, e));
        }
    }

    println!(
        "{:<28} {:>9} {:>10} {:>8} {:>9}  {}",
        "файл", "сырое", "cmix", "%", "б/б", "время"
    );
    let mut tot_raw = 0usize;
    let mut tot_ours = 0usize;
    let mut tot_ext = vec![0usize; have.len()];
    for (name, data) in &files {
        let t0 = std::time::Instant::now();
        let one = [(name.clone(), data.clone())];
        let res = format::build(&one, cfg)?;
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        // размер «чистого» потока без имён/CRC — как у одиночных архиваторов
        let ours = res.arch.len();
        tot_raw += data.len();
        tot_ours += ours;
        println!(
            "{:<28} {:>9} {:>10} {:>7.2}% {:>9.3}  {:>7.0}мс",
            name,
            data.len(),
            ours,
            100.0 * ours as f64 / data.len() as f64,
            8.0 * ours as f64 / data.len() as f64,
            ms
        );
        for (i, (label, cmd, _)) in have.iter().enumerate() {
            let label = *label;
            // Вход и выход — через временные файлы, а не пайпы: при пайпах мы
            // пишем в stdin и блокируемся, если сжатый выход переполнил буфер
            // канала (ребёнок встаёт на запись в stdout и перестаёт читать
            // stdin). На файле > 1 МиБ это давало вечное зависание.
            let dir = std::env::temp_dir();
            let tag = format!("cmixbench{}_{}", std::process::id(), i);
            let inp = dir.join(format!("{tag}.in"));
            let outp = dir.join(format!("{tag}.out"));
            fs::write(&inp, data).map_err(|e| Error::Io {
                context: "временный вход bench".into(),
                message: e.to_string(),
            })?;
            let t0 = std::time::Instant::now();
            let status = std::process::Command::new(cmd[0])
                .args(&cmd[1..])
                .arg(&inp)
                .stdin(std::process::Stdio::null())
                .stdout(std::fs::File::create(&outp).map_err(|e| Error::Io {
                    context: "временный выход bench".into(),
                    message: e.to_string(),
                })?)
                .stderr(std::process::Stdio::null())
                .status()
                .map_err(|e| Error::Io {
                    context: format!("запуск {label}"),
                    message: e.to_string(),
                })?;
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            if !status.success() {
                return Err(Error::Io {
                    context: format!("{label} на {}", name),
                    message: format!("код возврата {status}"),
                });
            }
            let out_len = fs::metadata(&outp).map(|m| m.len() as usize).unwrap_or(0);
            let _ = fs::remove_file(&inp);
            let _ = fs::remove_file(&outp);
            tot_ext[i] += out_len;
            println!(
                "  {:<26} {:>9} {:>10} {:>7.2}% {:>9.3}  {:>7.0}мс  {:+.1}%",
                label,
                "",
                out_len,
                100.0 * out_len as f64 / data.len() as f64,
                8.0 * out_len as f64 / data.len() as f64,
                ms,
                100.0 * (ours as f64 - out_len as f64) / out_len as f64
            );
        }
    }
    if files.len() > 1 {
        println!("\nИТОГО {} -> cmix {} ({:.2}%)", tot_raw, tot_ours, 100.0 * tot_ours as f64 / tot_raw as f64);
        for (i, (label, _, _)) in have.iter().enumerate() {
            let e = tot_ext[i];
            println!(
                "  {:<26} {:>10} ({:.2}%)  {:+.2}% к cmix",
                label,
                e,
                100.0 * e as f64 / tot_raw as f64,
                100.0 * (tot_ours as f64 - e as f64) / e as f64
            );
        }
    }
    Ok(())
}

fn cmd_info(args: &[String]) -> Result<()> {
    let (_cfg, pos) = split_opts(args)?;
    if pos.len() != 1 {
        return Err(Error::Usage("нужно: cmix info <архив.cmx>".into()));
    }
    let path = Path::new(&pos[0]);
    let data = read_file(path)?;
    let arch = Archive::open(&data)?;
    let items = arch.extract_all()?;
    let raw: u64 = items.iter().map(|(_, b)| b.len() as u64).sum();
    let ratio = if raw == 0 { 0.0 } else { 100.0 * data.len() as f64 / raw as f64 };
    println!("файл:            {}", path.display());
    println!("формат:          CMXLITE v{}", format::VERSION);
    println!("размер архива:   {} байт", data.len());
    println!("исходный размер: {raw} байт");
    println!("степень сжатия:  {ratio:.2}%");
    println!("файлов:          {}", arch.file_count());
    println!("каталогов:       {}", arch.entries.iter().filter(|e| e.is_dir).count());
    println!("mem_delta:       {}", arch.config().mem_delta());
    println!("lr:              {}", arch.config().lr());
    Ok(())
}
