use super::runtime::XRAY;
use crate::{Result, release};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
    net::IpAddr,
    path::Path,
    sync::{Arc, OnceLock, RwLock},
};
use zip::ZipArchive;

pub fn asset(name: &str) -> Result<Vec<u8>> {
    let sha = match name {
        "geosite.dat" => "daaae9760ab5e687845817967257a6e9883d42ac9c09f4b774a32bd5cb39b4d7",
        "geoip.dat" => "283119b5c7679d3cc9a750e1b6da693ecfd42e5d5036b57f0c2d0505f76e36f4",
        "wintun.dll" => "e5da8447dc2c320edc0fc52fa01885c103de8c118481f683643cacc3220dafce",
        _ => return Err("Нет ресурса".into()),
    };
    let mut buf = Vec::new();
    ZipArchive::new(Cursor::new(XRAY))
        .and_then(|mut z| {
            z.by_name(name)?.read_to_end(&mut buf)?;
            Ok(())
        })
        .map_err(|_| format!("Не удалось распаковать {name}"))?;
    if release::hash(&buf) != sha {
        return Err(format!("Не совпадает SHA-256 {name}"));
    }
    Ok(buf)
}

pub fn ensure(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let path = dir.join(name);
    if !path.exists() {
        release::save(&path, data)?
    }
    if std::fs::read(path).is_ok_and(|v| v == data) {
        Ok(())
    } else {
        Err(format!("Проверка {name} не пройдена"))
    }
}

// The two tables use the same length-delimited
// wrapper in common/geodata/geodat.proto. Keep slices, not copies of each domain.
fn int(input: &mut &[u8]) -> Option<usize> {
    let mut x = 0;
    for shift in (0..35).step_by(7) {
        let (&b, rest) = input.split_first()?;
        *input = rest;
        x |= usize::from(b & 127) << shift;
        if b & 128 == 0 {
            return Some(x);
        }
    }
    None
}
fn field<'a>(input: &mut &'a [u8], tag: usize) -> Option<&'a [u8]> {
    if int(input)? != tag {
        return None;
    }
    let length = int(input)?;
    let (value, rest) = input.split_at_checked(length)?;
    *input = rest;
    Some(value)
}
pub(super) struct Table {
    pub bytes: Vec<u8>,
    pub groups: BTreeMap<String, std::ops::Range<usize>>,
}
impl Table {
    pub fn parse(bytes: Vec<u8>) -> Result<Self> {
        let mut groups = BTreeMap::new();
        let mut buf = bytes.as_slice();
        while !buf.is_empty() {
            let mut item = field(&mut buf, 10).ok_or("Ошибка таблицы геоданных")?;
            let code = std::str::from_utf8(field(&mut item, 10).ok_or("Нет имени группы")?)
                .map_err(|_| "Ошибка имени группы")?;
            let end = bytes.len() - buf.len();
            if code.is_empty()
                || code.len() > 192
                || code.chars().any(|c| c.is_control() || c == ':')
                || groups.len() > 50000
                || item.first() != Some(&18)
            {
                return Err("Повреждённая группа геоданных".into());
            }
            if groups
                .insert(code.to_ascii_lowercase(), end - item.len()..end)
                .is_some()
            {
                return Err("Повтор названия группы".into());
            }
        }
        Ok(Self { bytes, groups })
    }
}
type Pair = (String, [Arc<Table>; 2]);
static LIVE: RwLock<Option<Pair>> = RwLock::new(None);
pub fn activate(key: String, tables: [Arc<Table>; 2]) {
    *LIVE.write().unwrap() = Some((key, tables));
}
pub fn generation() -> String {
    LIVE.read()
        .unwrap()
        .as_ref()
        .map(|p| p.0.clone())
        .unwrap_or_default()
}
fn table(ip: bool) -> Result<Arc<Table>> {
    if let Some((_, pair)) = LIVE.read().unwrap().as_ref() {
        return Ok(pair[ip as usize].clone());
    }
    static IP: OnceLock<Result<Arc<Table>>> = OnceLock::new();
    static DNS: OnceLock<Result<Arc<Table>>> = OnceLock::new();
    let (slot, name) = if ip {
        (&IP, "geoip.dat")
    } else {
        (&DNS, "geosite.dat")
    };
    slot.get_or_init(|| asset(name).and_then(Table::parse).map(Arc::new))
        .clone()
}
pub fn codes(ip: bool) -> Result<Vec<String>> {
    Ok(table(ip)?.groups.keys().cloned().collect())
}
pub fn known(ip: bool, code: &str) -> bool {
    table(ip).is_ok_and(|t| t.groups.contains_key(code))
}
pub fn folder(dir: &Path) -> std::path::PathBuf {
    dir.join("catalog-v1")
}
pub fn install(dir: &Path, tun: bool) -> Result<()> {
    for (ip, name) in [(true, "geoip.dat"), (false, "geosite.dat")] {
        let data = table(ip)?;
        let path = folder(dir).join(name);
        if !std::fs::read(&path).is_ok_and(|v| v == data.bytes) {
            release::save(&path, &data.bytes)?;
        }
    }
    if tun {
        ensure(dir, "wintun.dll", &asset("wintun.dll")?)?
    }
    Ok(())
}
pub fn suffix(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|s| s.ends_with('.'))
}
pub fn contains(net: IpAddr, bits: u8, ip: IpAddr) -> bool {
    match (net, ip) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            (u32::from(a) ^ u32::from(b)).leading_zeros() >= u32::from(bits)
        }
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            (u128::from(a) ^ u128::from(b)).leading_zeros() >= u32::from(bits)
        }
        _ => false,
    }
}
pub fn matches(code: &str, host: &str, ip: Option<IpAddr>) -> Result<bool> {
    let t = table(ip.is_some())?;
    let Some(range) = t.groups.get(code) else {
        return Ok(false);
    };
    let mut buf = &t.bytes[range.clone()];
    while let Some(mut item) = field(&mut buf, 18) {
        if let Some(ip) = ip {
            let Some(net) = field(&mut item, 10) else {
                continue;
            };
            let net = match net.len() {
                4 => IpAddr::from(<[u8; 4]>::try_from(net).unwrap()),
                16 => IpAddr::from(<[u8; 16]>::try_from(net).unwrap()),
                _ => continue,
            };
            let bits = if int(&mut item) == Some(16) {
                int(&mut item).unwrap_or(0)
            } else {
                0
            };
            if contains(net, bits as u8, ip) {
                return Ok(true);
            }
        } else {
            let kind = if item.first() == Some(&8) {
                item = &item[1..];
                int(&mut item).unwrap_or(0)
            } else {
                0
            };
            let Some(s) = field(&mut item, 18).and_then(|s| std::str::from_utf8(s).ok()) else {
                continue;
            };
            if match kind {
                0 => host.contains(s),
                1 => regex::Regex::new(s).is_ok_and(|r| r.is_match(host)),
                2 => suffix(host, s),
                3 => host == s,
                _ => false,
            } {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
