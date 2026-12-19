use crate::{
    Result, engine,
    release::{self, Bundle},
};
use serde::{Deserialize, Serialize};
use std::{fs, net::IpAddr, path::PathBuf};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const PREFS: &str = r"Software\ZapretManager";
const ALL: &str = r"lists\ipset-all.txt";
const BACKUP: &str = r"lists\ipset-all.txt.backup";
const FAKE_D: &str = r"bin\ACTIVE_DISCORD_UDP.bin";
const FAKE_G: &str = r"bin\ACTIVE_GAME_UDP.bin";
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Filters {
    pub game: String,
    pub tcp: String,
    pub udp: String,
    pub ipset: String,
    pub ws: String,
    pub discord: String,
    pub games: String,
    pub updates: bool,
}
impl Default for Filters {
    fn default() -> Self {
        Self {
            game: "disabled".into(),
            tcp: "1024-65535".into(),
            udp: "1024-65535".into(),
            ipset: "none".into(),
            ws: "ws-disorder".into(),
            discord: String::new(),
            games: String::new(),
            updates: true,
        }
    }
}
pub fn ports_valid(value: &str) -> bool {
    let port = |v: &str| {
        if !v.starts_with('0') && v.bytes().all(|c| c.is_ascii_digit()) {
            v.parse::<u16>().ok()
        } else {
            None
        }
    };
    value.len() <= 1024
        && value.split(',').all(|segment| {
            let (a, b) = segment.split_once('-').unwrap_or((segment, segment));
            matches!((port(a),port(b)),(Some(x),Some(y)) if x<=y)
        })
}
pub fn fakes(b: &Bundle) -> Vec<String> {
    let mut list: Vec<_> = b
        .files
        .iter()
        .filter_map(|(path, _)| {
            path.strip_prefix(r"bin\")
                .filter(|p| p.ends_with(".bin") && !p.starts_with("ACTIVE_"))
                .map(str::to_owned)
        })
        .collect();
    list.sort();
    list
}
fn bytes<'a>(b: &'a Bundle, name: &str) -> Result<&'a [u8]> {
    b.files
        .iter()
        .find(|f| f.0 == name)
        .map(|p| p.1.as_slice())
        .ok_or_else(|| format!("В релизе отсутствует {name}"))
}
pub fn defaults(b: &Bundle) -> [String; 2] {
    [FAKE_D, FAKE_G].map(|name| {
        fakes(b)
            .into_iter()
            .find(|f| bytes(b, name).ok() == bytes(b, &format!(r"bin\{f}")).ok())
            .unwrap_or_else(|| "из сборки".into())
    })
}
impl Filters {
    pub fn load() -> Self {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(PREFS)
            .and_then(|k| k.get_value::<String, _>("Filters"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> Result<()> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(PREFS)
            .map_err(|e| e.to_string())?;
        let data = serde_json::to_string(self).map_err(|e| e.to_string())?;
        key.set_value("Filters", &data).map_err(|e| e.to_string())
    }
    pub fn ports(&self) -> (&str, &str) {
        (
            if matches!(self.game.as_str(), "all" | "tcp") {
                &self.tcp
            } else {
                "12"
            },
            if matches!(self.game.as_str(), "all" | "udp") {
                &self.udp
            } else {
                "12"
            },
        )
    }
    pub fn validate(&self, b: &Bundle) -> Result<()> {
        if !matches!(self.game.as_str(), "disabled" | "tcp" | "udp" | "all")
            || !matches!(self.ipset.as_str(), "none" | "any" | "loaded")
            || !matches!(
                self.ws.as_str(),
                "disabled" | "ws-disorder" | "ws-disorder2" | "ws-fake"
            )
        {
            return Err("Неизвестный режим фильтра".into());
        }
        for (name, range) in [("TCP", &self.tcp), ("UDP", &self.udp)] {
            if !ports_valid(range) {
                return Err(format!(
                    "{name} — укажите порты 1–65535 через запятую, например 1024-1934,1936-65535"
                ));
            }
        }
        let options = fakes(b);
        for fake in [&self.discord, &self.games] {
            if !fake.is_empty() && !options.contains(fake) {
                return Err("Выберите UDP-шаблон из текущей сборки.".into());
            }
        }
        Ok(())
    }
}
pub fn validate_list(data: &[u8]) -> Result<usize> {
    if data.is_empty() || data.len() > 8 * 1024 * 1024 {
        return Err("Некорректный размер IPSet".into());
    }
    let mut count = 0;
    for line in std::str::from_utf8(data)
        .map_err(|e| e.to_string())?
        .lines()
    {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (ip, prefix) = line.split_once('/').ok_or("Некорректный формат IPSet")?;
        let ip: IpAddr = ip.parse().map_err(|_| "Некорректный IP-адрес")?;
        let mask: u8 = prefix.parse().map_err(|_| "Некорректная маска")?;
        if mask == 0 || mask > if ip.is_ipv4() { 32 } else { 128 } {
            return Err("Недопустимая маска IPSet".into());
        }
        count += 1;
    }
    if count == 0 {
        return Err("Пустой IPSet".into());
    }
    Ok(count)
}
fn list_path() -> Result<PathBuf> {
    let home = std::env::var_os("LOCALAPPDATA").ok_or("Нет LocalAppData")?;
    Ok(PathBuf::from(home).join(r"local.zapret.manager\ipset-service.txt"))
}
pub fn update_list() -> Result<usize> {
    let data = release::fetch(
        "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/refs/heads/main/.service/ipset-service.txt",
        "25",
    )?;
    let count = validate_list(&data)?;
    release::save(&list_path()?, &data)?;
    Ok(count)
}
pub fn list(b: &Bundle) -> Result<(Vec<u8>, bool)> {
    let path = list_path()?;
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() <= 8 * 1024 * 1024
    {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        if validate_list(&data).is_ok() {
            return Ok((data, true));
        }
    }
    let data = bytes(b, BACKUP)?;
    validate_list(data)?;
    Ok((data.to_vec(), false))
}
fn configured(source: &Bundle, filters: &Filters, custom: Option<&[u8]>) -> Result<Bundle> {
    filters.validate(source)?;
    let mut b = source.clone();
    for (name, argv) in &mut b.profiles {
        *argv = engine::parse_args(&b.templates[name], &b.service, filters)?;
        if argv.iter().map(|arg| arg.len() + 4).sum::<usize>() > 30000 {
            return Err("Слишком длинная команда. Сократите диапазоны портов.".into());
        }
    }
    for (path, data) in &mut b.files {
        match path.as_str() {
            ALL => {
                *data = match filters.ipset.as_str() {
                    "any" => vec![],
                    "loaded" => {
                        let data = if let Some(v) = custom {
                            v
                        } else {
                            bytes(source, BACKUP)?
                        };
                        validate_list(data)?;
                        data.to_vec()
                    }
                    _ => b"203.0.113.113/32\r\n".to_vec(),
                }
            }
            FAKE_D | FAKE_G => {
                let name = if path == FAKE_D {
                    &filters.discord
                } else {
                    &filters.games
                };
                if !name.is_empty() {
                    *data = bytes(source, &format!(r"bin\{name}"))?.to_vec()
                }
            }
            _ => (),
        }
    }
    Ok(b)
}
#[derive(Clone)]
pub struct Runtime {
    pub bin: PathBuf,
    profiles: std::sync::Arc<Vec<(String, Vec<String>)>>,
}
impl Runtime {
    pub fn args(&self, id: usize) -> Result<&[String]> {
        self.profiles
            .get(id)
            .map(|p| p.1.as_slice())
            .ok_or("Нет стратегии".into())
    }
}
pub fn package(filters: &Filters) -> Result<Bundle> {
    let source = release::current();
    let data = if filters.ipset == "loaded" {
        Some(list(source)?.0)
    } else {
        None
    };
    configured(source, filters, data.as_deref())
}
pub fn prepare(filters: &Filters) -> Result<Runtime> {
    install_runtime(package(filters)?)
}

pub fn routed_bundle() -> Result<Bundle> {
    let b = release::routing_bundle()?;
    let mut b = configured(
        &b,
        &Filters {
            game: "all".into(),
            ipset: "any".into(),
            ws: "disabled".into(),
            ..Default::default()
        },
        None,
    )?;
    // Every non-template profile must positively match the isolated exit.
    // A negative filter would let unknown processes through.
    for (_, args) in &mut b.profiles {
        let mut guarded = vec!["--applist=zm:zm-zapret.exe".to_string()];
        for part in args.split(|arg| arg == "--new") {
            if guarded.len() > 1 {
                guarded.push("--new".to_string())
            }
            guarded.extend_from_slice(part);
            if !part.iter().any(|a| a.starts_with("--template=")) {
                guarded.push("--filter-applist=zm".to_string());
            }
        }
        *args = guarded;
    }
    Ok(b)
}
pub fn install_runtime(mut b: Bundle) -> Result<Runtime> {
    // Keep active files immutable, including when a Windows service still uses an older set.
    let mut fingerprint = Vec::new();
    for (key, value) in &b.files {
        if matches!(key.as_str(), FAKE_D | FAKE_G | ALL) {
            fingerprint.extend_from_slice(release::hash(value).as_bytes());
        }
    }
    b.tag = format!("{}-{}", b.tag, &release::hash(&fingerprint)[..16]);
    Ok(Runtime {
        bin: engine::install(&b)?,
        profiles: std::sync::Arc::new(b.profiles),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn route_isolation() {
        let b = super::routed_bundle().unwrap();
        let binary = super::bytes(&b, r"bin\winws2.exe").unwrap();
        assert!(binary.windows(16).any(|s| s == b"--filter-applist"));
        for (name, args) in b.profiles {
            for segment in args.split(|v| v == "--new") {
                assert!(
                    segment
                        .iter()
                        .any(|a| a.starts_with("--template=") || a == "--filter-applist=zm"),
                    "{name}"
                );
            }
        }
    }
    use super::*;
    #[test]
    #[ignore = "requires administrator privileges, checks parameters only"]
    fn validate_filters() {
        use std::{io::Write, os::windows::process::CommandExt, process::Command};
        assert!(engine::admin());
        let b = release::current();
        let dir = release::root()
            .unwrap()
            .join(format!("Validation-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut log = fs::File::create(release::root().unwrap().join("filters-check.log")).unwrap();
        let mut passed = 0;
        for game in ["disabled", "all", "tcp", "udp"] {
            for ws in ["disabled", "ws-disorder", "ws-disorder2", "ws-fake"] {
                let f = Filters {
                    game: game.into(),
                    tcp: "1200-1934,1936-65535".into(),
                    udp: "5000-5500,7000".into(),
                    ws: ws.into(),
                    ipset: match game {
                        "disabled" => "none",
                        "udp" => "any",
                        _ => "loaded",
                    }
                    .into(),
                    discord: "stun.bin".into(),
                    games: "stun2.bin".into(),
                    ..Default::default()
                };
                let package = configured(b, &f, None).unwrap();
                let root = dir.join(game);
                engine::materialize(&root, &package).unwrap();
                let bin = root.join("bin");
                let mut cmd = Command::new(bin.join("winws2.exe"));
                cmd.arg("--dry-run");
                if game == "tcp" {
                    cmd.arg("--chdir");
                }
                let out = cmd
                    .args(&package.profiles[0].1)
                    .current_dir(&bin)
                    .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                    .output()
                    .unwrap();
                writeln!(
                    log,
                    "General · {game} · {ws} · {} · {}",
                    f.ipset, out.status
                )
                .unwrap();
                if out.status.success() {
                    passed += 1
                } else {
                    writeln!(log, "{out:?}").unwrap()
                }
            }
        }
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(passed, 16);
    }
    #[test]
    fn ports() {
        for value in ["1", "65535", "1024-1934,1936-65535", "1,5,50-55"] {
            assert!(ports_valid(value))
        }
        for value in [
            "",
            "0",
            "01",
            "65536",
            "1-0",
            "80,,3",
            "1-2-3",
            "5-4",
            "+1",
            "1,",
            "443 --new",
        ] {
            assert!(!ports_valid(value))
        }
    }
    #[test]
    fn every_profile() {
        let source = release::current();
        for mode in ["disabled", "tcp", "udp", "all"] {
            for ws in ["disabled", "ws-disorder", "ws-disorder2", "ws-fake"] {
                let f = Filters {
                    game: mode.into(),
                    ws: ws.into(),
                    tcp: "2000-2080,2999".into(),
                    udp: "5000-5100".into(),
                    ..Default::default()
                };
                let b = configured(source, &f, None).unwrap();
                for (name, args) in b.profiles {
                    let tcp = if mode == "all" || mode == "tcp" {
                        "2000-2080,2999"
                    } else {
                        "12"
                    };
                    let udp = if mode == "all" || mode == "udp" {
                        "5000-5100"
                    } else {
                        "12"
                    };
                    assert!(args[0].ends_with(&format!(",{tcp}")), "{name}");
                    assert!(args[1].ends_with(&format!(",{udp}")), "{name}");
                    assert_eq!(
                        args.iter().any(|a| a == "--name=GooglevideoWS"),
                        ws != "disabled"
                    );
                    assert_eq!(
                        args.iter().any(|a| a == "--blob=gz:0x00000000"),
                        ws == "ws-fake"
                    );
                }
            }
        }
    }
    #[test]
    fn effective_files() {
        let b = release::current();
        let f = Filters {
            discord: "stun.bin".into(),
            games: "stun2.bin".into(),
            ipset: "any".into(),
            ..Default::default()
        };
        let edited = configured(b, &f, None).unwrap();
        assert_eq!(bytes(&edited, ALL).unwrap(), b"");
        assert_eq!(
            bytes(&edited, FAKE_D).unwrap(),
            bytes(b, r"bin\stun.bin").unwrap()
        );
        assert_eq!(
            bytes(&edited, FAKE_G).unwrap(),
            bytes(b, r"bin\stun2.bin").unwrap()
        );
        let f = Filters {
            ipset: "loaded".into(),
            ..Default::default()
        };
        assert!(
            validate_list(bytes(&configured(b, &f, None).unwrap(), ALL).unwrap()).unwrap() > 1000
        );
        assert!(configured(b, &f, Some(b"bad")).is_err());
        assert!(
            configured(
                b,
                &Filters {
                    games: r"..\foo.bin".into(),
                    ..f
                },
                None
            )
            .is_err()
        );
    }
}
