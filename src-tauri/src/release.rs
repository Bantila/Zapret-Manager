use crate::{Result, engine};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Cursor, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use zip::ZipArchive;

const EMBEDDED: &[u8] = include_bytes!("../../.local/flow.zip");
const DIGEST: &str = "d684dd566ff286a4c4fc5615e06455058859f01e98142e2853468a9509ac3d70";
pub const BASE: &str = "2.0.0";
const API: &str = "https://api.github.com/repos/Flowseal/zapret-discord-youtube/releases/latest";
const MAX: usize = 16 * 1024 * 1024;
static CURRENT: OnceLock<Bundle> = OnceLock::new();

#[derive(Clone)]
pub struct Bundle {
    pub templates: std::collections::BTreeMap<String, String>,
    pub service: String,
    pub utilities: Vec<(String, Vec<u8>)>,
    pub tag: String,
    pub profiles: Vec<(String, Vec<String>)>,
    pub files: Vec<(String, Vec<u8>)>,
}
pub fn current() -> &'static Bundle {
    CURRENT.get_or_init(embedded)
}
fn embedded() -> Bundle {
    decode(BASE, EMBEDDED, DIGEST).expect("Invalid embedded Flowseal bundle")
}

pub fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn version(tag: &str) -> Option<(u32, u32, u32, String)> {
    if tag.len() > 26 {
        return None;
    }
    let mut nums = tag.split('.');
    let major = nums.next()?.parse().ok()?;
    let minor = nums.next()?.parse().ok()?;
    let tail = nums.next()?;
    let num = tail.trim_end_matches(|c: char| c.is_ascii_lowercase());
    if nums.next().is_some() || major != 2 || tag.contains('+') || tail.len() - num.len() > 1 {
        return None;
    }
    Some((
        major,
        minor,
        num.parse().ok()?,
        tail[num.len()..].to_string(),
    ))
}
fn profile_key(name: &str) -> (u8, usize, &str) {
    let group = match name {
        "General" => 0,
        n if n.starts_with("ALT") => 1,
        n if n.starts_with("SIMPLE") => 2,
        "EXP" => 4,
        _ => 3,
    };
    (group, name.len(), name)
}
const ROUTE_REV: &str = "25e5ea9d7ac0938bbfbce8e13537cb15f14d227e";
pub fn routing_bundle() -> Result<Bundle> {
    unpack(
        ROUTE_REV,
        include_bytes!("../../.local/flow-route.zip"),
        "d78cf31e08256e69fa30f0977defabe3fbabbfc51dd3f6ec24baa9bb5f9e75a4",
    )
}
fn decode(tag: &str, data: &[u8], digest: &str) -> Result<Bundle> {
    if version(tag).is_none() {
        return Err("Недопустимая версия".into());
    }
    unpack(tag, data, digest)
}
fn unpack(tag: &str, data: &[u8], digest: &str) -> Result<Bundle> {
    if data.len() > MAX || hash(data) != digest {
        return Err("Не совпали версия или SHA-256 архива".into());
    }
    let mut zip = ZipArchive::new(Cursor::new(data)).map_err(|e| e.to_string())?;
    if zip.len() > 512 {
        return Err("В архиве слишком много файлов".into());
    }
    let mut files = vec![];
    let mut templates = std::collections::BTreeMap::new();
    let mut utilities = vec![];
    let mut service = String::new();
    let mut limit = 32 * 1024 * 1024u64;
    let prefix = format!("zapret-discord-youtube-{tag}/");
    for idx in 0..zip.len() {
        let item = zip.by_index(idx).map_err(|e| e.to_string())?;
        if item.is_dir() {
            continue;
        }
        if item.enclosed_name().is_none() || item.is_symlink() {
            return Err("Недопустимый путь ZIP".into());
        }
        let Some(rel) = item
            .name()
            .map_err(|e| e.to_string())?
            .strip_prefix(&prefix)
            .map(str::to_owned)
        else {
            continue;
        };
        let profile = rel.starts_with("general") && rel.ends_with(".bat") && !rel.contains('/');
        let runtime = rel.split_once('/').is_some_and(|(dir, name)| {
            matches!(dir, "lua" | "bin" | "lists")
                && !name.is_empty()
                && !name.starts_with('.')
                && !name.ends_with('.')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        });
        let tool = matches!(rel.as_str(), "utils/targets.txt" | "utils/test zapret.ps1");
        if !profile && !runtime && rel != "service.bat" && !tool {
            continue;
        }
        let mut bytes = Vec::new();
        item.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        limit = limit
            .checked_sub(bytes.len() as u64)
            .ok_or("Превышен размер пакета")?;
        if tool {
            utilities.push((rel.replace('/', r"\"), bytes));
        } else if runtime {
            let path = rel.replace('/', r"\");
            if files
                .iter()
                .any(|(s, _): &(String, Vec<u8>)| s.eq_ignore_ascii_case(&path))
            {
                return Err("Дубликат файла".into());
            }
            files.push((path, bytes));
        } else if profile {
            let name = if rel == "general.bat" {
                "General"
            } else {
                rel.strip_prefix("general (")
                    .and_then(|s| s.strip_suffix(").bat"))
                    .ok_or("Неизвестный формат имени стратегии")?
            };
            if !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" -_".contains(&c))
            {
                return Err("Недопустимое имя профиля".into());
            }
            templates.insert(
                name.to_owned(),
                String::from_utf8(bytes).map_err(|e| e.to_string())?,
            );
        } else {
            service = String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    for required in [
        r"bin\winws2.exe",
        r"bin\WinDivert.dll",
        r"bin\WinDivert64.sys",
        r"bin\cygwin1.dll",
    ] {
        if !files.iter().any(|(s, b)| s == required && !b.is_empty()) {
            return Err(format!("Нет {required}"));
        }
    }
    let mut profiles = vec![];
    for (name, template) in &templates {
        let argv = engine::parse_args(template, &service, &crate::filters::Filters::default())?;
        for arg in &argv {
            if let Some((_, path)) = arg.split_once(r"..\")
                && !files.iter().any(|(s, _)| s == path)
                && !engine::USERS.iter().any(|p| p.0 == path)
            {
                return Err(format!("Не найден файл профиля {path}"));
            }
        }
        profiles.push((name.clone(), argv));
    }
    profiles.sort_by(|a, b| profile_key(&a.0).cmp(&profile_key(&b.0)));
    if profiles.len() < 6 || profiles.len() > 100 || profiles[0].0 != "General" {
        return Err("Неполный каталог стратегий".into());
    }
    Ok(Bundle {
        templates,
        utilities,
        service,
        tag: tag.to_owned(),
        profiles,
        files,
    })
}

pub fn root() -> Result<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("ProgramFiles").ok_or("Нет Program Files")?)
            .join("Zapret Manager"),
    )
}
pub fn fetch(url: &str, timeout: &str) -> Result<Vec<u8>> {
    fetch_limit(url, timeout, MAX)
}
pub fn fetch_limit(url: &str, timeout: &str, limit: usize) -> Result<Vec<u8>> {
    let curl = PathBuf::from(env::var_os("SystemRoot").ok_or("Нет SystemRoot")?)
        .join(r"System32\curl.exe");
    let out = Command::new(curl)
        .args([
            "-q",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--location",
            "--max-redirs",
            "4",
            "--fail",
            "--silent",
            "--show-error",
            "--connect-timeout",
            "5",
            "--max-time",
            timeout,
            "--max-filesize",
            &limit.to_string(),
            "--user-agent",
            "ZapretManager/0.5",
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "GitHub недоступен (curl {})",
            out.status.code().unwrap_or(-1)
        ));
    }
    Ok(out.stdout)
}
fn latest() -> Result<(String, String, String)> {
    let json: serde_json::Value =
        serde_json::from_slice(&fetch(API, "9")?).map_err(|e| e.to_string())?;
    let tag = json["tag_name"].as_str().ok_or("Нет версии на GitHub")?;
    version(tag).ok_or("Новая версия несовместима с этим менеджером")?;
    let url = format!(
        "https://github.com/Flowseal/zapret-discord-youtube/releases/download/{tag}/zapret-discord-youtube-{tag}.zip"
    );
    let sha = json["assets"]
        .as_array()
        .and_then(|list| list.iter().find(|a| a["browser_download_url"] == url))
        .and_then(|a| a["digest"].as_str())
        .and_then(|s| s.strip_prefix("sha256:"))
        .ok_or("Нет SHA-256 релиза")?;
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Некорректный SHA-256".into());
    }
    Ok((tag.to_owned(), url, sha.to_owned()))
}
fn read_zip(path: &Path) -> Option<Vec<u8>> {
    if fs::metadata(path).ok()?.len() > MAX as u64 {
        return None;
    }
    fs::read(path).ok()
}
// Only an administrator can save the trusted offline copy. User downloads
// must match a freshly obtained GitHub digest on every privileged restart.
fn offline() -> Option<Bundle> {
    let dir = root().ok()?;
    let meta = fs::read_to_string(dir.join("installed.txt")).ok()?;
    let (tag, sha) = meta.split_once(' ')?;
    if version(tag)? <= version(BASE)? {
        return None;
    }
    decode(tag, &read_zip(&dir.join(format!("{tag}.zip")))?, sha).ok()
}
pub fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, path)
    };
    write().map_err(|e| e.to_string())
}
fn update(local: &Bundle, cache: &Path) -> Result<Option<Bundle>> {
    let (tag, url, digest) = latest()?;
    if version(&tag) <= version(&local.tag) {
        return Ok(None);
    }
    let temp = cache.join(format!("Flowseal-{tag}.zip"));
    let bytes = match read_zip(&temp).filter(|b| hash(b) == digest) {
        Some(bytes) => bytes,
        None => {
            let bytes = fetch(&url, "45")?;
            if hash(&bytes) != digest {
                return Err("SHA-256 архива не совпадает".into());
            }
            if !engine::admin() {
                save(&temp, &bytes)?
            }
            bytes
        }
    };
    let bundle = decode(&tag, &bytes, &digest)?;
    if engine::admin() {
        let dir = root()?;
        let bin = engine::install(&bundle)?;
        for (name, args) in &bundle.profiles {
            let status = Command::new(bin.join("winws2.exe"))
                .arg("--dry-run")
                .args(args)
                .current_dir(&bin)
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| e.to_string())?
                .status;
            if !status.success() {
                return Err(format!("Движок отклонил профиль {name}"));
            }
        }
        save(&dir.join(format!("{tag}.zip")), &bytes)?;
        save(
            &dir.join("installed.txt"),
            format!("{tag} {digest}").as_bytes(),
        )?;
    }
    Ok(Some(bundle))
}
pub fn manual(cache: &Path) -> Result<String> {
    Ok(if let Some(bundle) = update(current(), cache)? {
        if !engine::admin() {
            save(&cache.join("pending.txt"), bundle.tag.as_bytes())?;
        }
        format!(
            "Flowseal {} загружен. Перезапустите менеджер, чтобы перейти на новую версию.",
            bundle.tag
        )
    } else {
        "Установлена актуальная версия".into()
    })
}
pub fn initialize(cache: &Path, automatic: bool) -> String {
    let mut bundle = offline().unwrap_or_else(embedded);
    let pending = fs::read_to_string(cache.join("pending.txt"))
        .ok()
        .is_some_and(|tag| version(&tag) > version(&bundle.tag));
    let status = if !automatic && !pending {
        "Автопроверка выключена".into()
    } else {
        match update(&bundle, cache) {
            Ok(Some(new)) => {
                bundle = new;
                if engine::admin() {
                    "Обновление установлено".into()
                } else {
                    "Обновление загружено. Установка при запуске Zapret.".into()
                }
            }
            Ok(None) => "Установлена актуальная версия".into(),
            Err(e) => format!("Обновление пропущено. {e}"),
        }
    };
    assert!(CURRENT.set(bundle).is_ok());
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_integrity() {
        assert_eq!(embedded().profiles.len(), 24);
        assert!(decode(BASE, EMBEDDED, "bad").is_err());
        assert!(decode("2.0.0/..", EMBEDDED, DIGEST).is_err());
        assert!(version("2.0.10a") > version("2.0.9d"));
        assert!(version("2.0.0a") > version(BASE));
        assert!(version("3.0.0").is_none());
    }
    #[test]
    #[ignore = "live GitHub"]
    fn live_release() {
        let (tag, url, digest) = latest().unwrap();
        let data = fetch(&url, "45").unwrap();
        let release = decode(&tag, &data, &digest).unwrap();
        println!("Flowseal {tag} · {} profiles", release.profiles.len());
    }
}
