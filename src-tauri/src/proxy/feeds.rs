use super::geo::{self, Table};
use crate::{Result, now, release};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    net::IpAddr,
    path::{Path, PathBuf},
    sync::Arc,
};

const MB: usize = 1024 * 1024;
const SOURCES: [(&str, &str); 9] = [
    ("xtls", "XTLS/Xray-rules-dat"),
    ("dlc", "v2fly/domain-list-community"),
    ("loyal", "Loyalsoldier/v2ray-rules-dat"),
    ("meta", "MetaCubeX/meta-rules-dat"),
    ("ru", "runetfreedom/russia-v2ray-rules-dat"),
    ("refilter", "1andrevich/Re-filter-lists"),
    ("anti", "savely-krasovsky/antizapret-sing-box"),
    ("vernette", "vernette/rulesets"),
    ("itdog", "itdoginfo/allow-domains"),
];
#[derive(Clone, Serialize, Deserialize, Default)]
struct Record {
    version: String,
    hashes: [String; 2],
    checked: u64,
    error: String,
}
#[derive(Serialize, Deserialize)]
struct State {
    auto: bool,
    selected: Vec<String>,
    packs: BTreeMap<String, Record>,
    attempt: u64,
}
impl Default for State {
    fn default() -> Self {
        Self {
            auto: true,
            selected: vec!["xtls".into()],
            packs: BTreeMap::new(),
            attempt: 0,
        }
    }
}
fn read(root: &Path) -> Result<State> {
    let file = root.join("feeds.json");
    if !file.exists() {
        return Ok(State::default());
    }
    let state: State = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|_| "Не удалось прочитать данные обновления")?;
    for (id, r) in &state.packs {
        if !SOURCES.iter().any(|(s, _)| s == id)
            || r.hashes.iter().any(|h| {
                !h.is_empty() && (h.len() != 64 || !h.bytes().all(|c| c.is_ascii_hexdigit()))
            })
        {
            return Err("Неверный индекс баз".into());
        }
    }
    Ok(state)
}
fn save(root: &Path, state: &State) -> Result<()> {
    release::save(
        &root.join("feeds.json"),
        &serde_json::to_vec(state).map_err(|e| e.to_string())?,
    )
}
fn path(root: &Path, hash: &str) -> PathBuf {
    root.join(format!("rules-{hash}.dat"))
}
fn number(out: &mut Vec<u8>, mut v: usize) {
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7
    }
    out.push(v as u8)
}
fn field(out: &mut Vec<u8>, tag: u8, body: &[u8]) {
    out.push(tag);
    number(out, body.len());
    out.extend_from_slice(body)
}
fn group(out: &mut Vec<u8>, code: &str, entries: &[u8]) {
    if entries.is_empty() {
        return;
    }
    let mut head = vec![];
    field(&mut head, 10, code.to_ascii_uppercase().as_bytes());
    out.push(10);
    number(out, head.len() + entries.len());
    out.extend(head);
    out.extend_from_slice(entries);
}
fn domain(buf: &mut Vec<u8>, s: &str, exact: bool) -> Result<()> {
    let v = s.trim().trim_start_matches('.').trim_start_matches("*.");
    if v.is_empty() || v.len() > 512 || v.contains(['\n', '\r', ' ', '/', '<', '>']) {
        return Err("Некорректная запись домена".into());
    }
    let mut item = vec![8, if exact { 3 } else { 2 }];
    field(&mut item, 18, v.to_ascii_lowercase().as_bytes());
    field(buf, 18, &item);
    Ok(())
}
fn subnet(buf: &mut Vec<u8>, s: &str) -> Result<()> {
    let (ip, n) = super::routes::cidr(s)?;
    let mut item = vec![];
    match ip {
        IpAddr::V4(a) => field(&mut item, 10, &a.octets()),
        IpAddr::V6(a) => field(&mut item, 10, &a.octets()),
    }
    item.extend([16, n]);
    field(buf, 18, &item);
    Ok(())
}
fn sing(out: &mut [Vec<u8>; 2], name: &str, data: &[u8]) -> Result<()> {
    let input: Value = serde_json::from_slice(data).map_err(|_| "Некорректный JSON базы")?;
    let mut domains = vec![];
    let mut ips = vec![];
    for r in input["rules"].as_array().ok_or("Нет списка правил")? {
        for k in r.as_object().ok_or("Некорректное правило")?.keys() {
            if !matches!(
                k.as_str(),
                "ip_cidr" | "domain" | "domain_suffix" | "network" | "port_range"
            ) {
                return Err(format!("Неизвестное поле {k}"));
            }
        }
        if !r["network"].is_null() && r["network"] != json!(["udp"]) {
            return Err("Новый протокол".into());
        }
        if !r["port_range"].is_null()
            && (name != "discord" || r["port_range"] != json!(["50000:50099"]))
        {
            return Err("Изменились порты голосового чата".into());
        }
        for key in ["domain", "domain_suffix", "ip_cidr"] {
            for entry in r[key].as_array().into_iter().flatten() {
                let s = entry.as_str().ok_or("Некорректная запись")?;
                if key == "ip_cidr" {
                    subnet(&mut ips, s)?
                } else {
                    domain(&mut domains, s, key == "domain")?
                }
            }
        }
    }
    group(&mut out[0], name, &domains);
    group(&mut out[1], name, &ips);
    Ok(())
}
fn fetch(url: &str, limit: usize) -> Result<Vec<u8>> {
    let v = release::fetch_limit(url, if limit > 32 * MB { "420" } else { "120" }, limit)?;
    if v.is_empty() || v.len() > limit {
        return Err("Неверный размер базы".into());
    }
    Ok(v)
}
fn download(id: &str, repo: &str, prev: &Record, root: &Path) -> Result<Record> {
    let raw = matches!(id, "vernette" | "itdog");
    let endpoint = if raw {
        "commits/HEAD"
    } else {
        "releases/latest"
    };
    let meta: Value = serde_json::from_slice(&fetch(
        &format!("https://api.github.com/repos/{repo}/{endpoint}"),
        3 * MB,
    )?)
    .map_err(|_| "Некорректный ответ GitHub")?;
    let version = if raw {
        meta["sha"].as_str().ok_or("Нет версии")?.to_owned()
    } else {
        format!(
            "{} · {}",
            meta["tag_name"].as_str().ok_or("Нет тега")?,
            &release::hash(
                meta["assets"]
                    .as_array()
                    .ok_or("Нет файлов")?
                    .iter()
                    .map(|a| a["digest"].as_str().unwrap_or(""))
                    .collect::<String>()
                    .as_bytes()
            )[..10]
        )
    };
    if version == prev.version
        && prev
            .hashes
            .iter()
            .all(|h| h.is_empty() || fs::read(path(root, h)).is_ok_and(|b| release::hash(&b) == *h))
    {
        return Ok(Record {
            checked: now(),
            error: String::new(),
            ..prev.clone()
        });
    }
    let asset = |name: &str| -> Result<Vec<u8>> {
        let a = meta["assets"]
            .as_array()
            .and_then(|v| v.iter().find(|f| f["name"] == name))
            .ok_or_else(|| format!("Нет файла {name}"))?;
        let url = a["browser_download_url"].as_str().ok_or("Нет URL")?;
        if !url.to_ascii_lowercase().starts_with(
            &format!("https://github.com/{repo}/releases/download/").to_ascii_lowercase(),
        ) {
            return Err("Неожиданный адрес файла".into());
        }
        let bytes = fetch(url, 128 * MB)?;
        if a["digest"] != format!("sha256:{}", release::hash(&bytes)) || a["size"] != bytes.len() {
            return Err(format!("Не совпадает SHA-256 или размер {name}"));
        }
        Ok(bytes)
    };
    let mut data = [vec![], vec![]];
    if raw {
        if version.len() != 40 || !version.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Ошибка версии".into());
        }
        if id == "itdog" {
            for k in ["inside", "outside"] {
                let text = fetch(
                    &format!(
                        "https://raw.githubusercontent.com/{repo}/{version}/Russia/{k}-raw.lst"
                    ),
                    8 * MB,
                )?;
                let mut list = vec![];
                for s in std::str::from_utf8(&text)
                    .map_err(|_| "Ожидался UTF-8")?
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.starts_with('#'))
                {
                    domain(&mut list, s, false)?
                }
                group(&mut data[0], k, &list)
            }
        } else {
            let archive = fetch(
                &format!("https://codeload.github.com/{repo}/zip/{version}"),
                32 * MB,
            )?;
            let mut zip =
                zip::ZipArchive::new(Cursor::new(archive)).map_err(|_| "Ошибка архива правил")?;
            for name in ["discord-full", "roblox", "telegram"] {
                let mut body = vec![];
                zip.by_name(&format!("rulesets-{version}/json/{name}.json"))
                    .map_err(|_| "В архиве отсутствуют правила")?
                    .take(2 * MB as u64)
                    .read_to_end(&mut body)
                    .map_err(|e| e.to_string())?;
                sing(&mut data, name.trim_end_matches("-full"), &body)?;
            }
            for name in [
                "claude",
                "copilot",
                "gemini",
                "grok",
                "instagram",
                "linkedin",
                "netflix",
                "nintendo",
                "openai",
                "spotify",
                "tiktok",
                "whatsapp",
                "x",
                "youtube",
            ] {
                let mut body = String::new();
                zip.by_name(&format!("rulesets-{version}/raw/{name}.txt"))
                    .map_err(|_| format!("Нет {name}"))?
                    .take(MB as u64)
                    .read_to_string(&mut body)
                    .map_err(|e| e.to_string())?;
                let mut list = vec![];
                for s in body.lines().filter(|s| !s.trim().is_empty()) {
                    domain(&mut list, s, false)?
                }
                group(&mut data[0], name, &list)
            }
        }
    } else if id == "anti" {
        sing(&mut data, "antizapret", &asset("antizapret-ruleset.json")?)?
    } else if id == "dlc" {
        data[0] = asset("dlc.dat")?
    } else {
        data[0] = asset("geosite.dat")?;
        data[1] = asset(if id == "xtls" {
            "geoip-lite.dat"
        } else {
            "geoip.dat"
        })?;
    }
    let mut record = Record {
        version,
        checked: now(),
        ..Default::default()
    };
    for (i, bytes) in data.into_iter().enumerate() {
        if bytes.is_empty() {
            if i == 0 || !matches!(id, "itdog" | "dlc") {
                return Err("Пустая база".into());
            }
            continue;
        }
        let table = Table::parse(bytes)?;
        if table.groups.is_empty()
            || id == "xtls"
                && !table
                    .groups
                    .contains_key(if i == 0 { "discord" } else { "ru" })
        {
            return Err("В базе отсутствуют обязательные группы".into());
        }
        if !prev.hashes[i].is_empty()
            && let Ok(old) = fs::read(path(root, &prev.hashes[i]))
            && let Ok(old) = Table::parse(old)
            && id != "xtls"
            && old.groups.keys().any(|k| !table.groups.contains_key(k))
        {
            return Err("Исчезла группа. Сохранена предыдущая версия".into());
        }
        let hash = release::hash(&table.bytes);
        release::save(&path(root, &hash), &table.bytes)?;
        record.hashes[i] = hash;
    }
    Ok(record)
}
fn build(root: &Path, state: &State, ip: usize) -> Result<Arc<Table>> {
    let base = Table::parse(geo::asset(if ip == 0 {
        "geosite.dat"
    } else {
        "geoip.dat"
    })?)?;
    let mut bytes = vec![];
    let mut over = std::collections::BTreeSet::new();
    for (id, pack) in &state.packs {
        let h = &pack.hashes[ip];
        if h.is_empty() {
            continue;
        }
        let body =
            fs::read(path(root, h)).map_err(|_| "Отсутствует файл базы, обновите источники")?;
        if release::hash(&body) != *h {
            return Err("Повреждена база правил, обновите источники".into());
        }
        let table = Table::parse(body)?;
        for (tag, range) in table.groups {
            let code = if id == "xtls" {
                over.insert(tag.clone());
                tag
            } else {
                format!("{id}-{tag}")
            };
            group(&mut bytes, &code, &table.bytes[range]);
        }
    }
    for (tag, range) in base.groups {
        if !over.contains(&tag) {
            group(&mut bytes, &tag, &base.bytes[range])
        }
    }
    Table::parse(bytes).map(Arc::new)
}
pub(super) fn sync(root: &Path) -> Result<()> {
    let state = read(root)?;
    if state.packs.is_empty() {
        return Ok(());
    }
    let key = release::hash(
        json!(
            state
                .packs
                .iter()
                .map(|(id, r)| (id, &r.hashes))
                .collect::<Vec<_>>()
        )
        .to_string()
        .as_bytes(),
    );
    if geo::generation() != key {
        geo::activate(key, [build(root, &state, 0)?, build(root, &state, 1)?])
    }
    Ok(())
}
pub(super) fn manage(
    root: &Path,
    action: &str,
    selection: Option<Vec<String>>,
    auto: Option<bool>,
) -> Result<Value> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let mut state = read(root)?;
    let mut changed = false;
    if action != "feeds" {
        let guard = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("feeds.lock"))
            .map_err(|e| e.to_string())?;
        guard.try_lock().map_err(|_| "Уже идёт обновление баз")?;
        state = read(root)?;
        if let Some(selected) = selection {
            state.selected = SOURCES
                .iter()
                .filter(|(k, _)| selected.iter().any(|s| s == k))
                .map(|(k, _)| k.to_string())
                .collect();
            state.auto = auto.unwrap_or(state.auto);
            save(root, &state)?;
        }
        if action == "update_feeds"
            || (action == "due_feeds" && state.auto && now().saturating_sub(state.attempt) >= 86400)
        {
            state.attempt = now();
            save(root, &state)?;
            for (id, repo) in SOURCES {
                if !state.selected.iter().any(|v| v == id) {
                    continue;
                }
                let old = state.packs.get(id).cloned().unwrap_or_default();
                match download(id, repo, &old, root) {
                    Ok(pack) => {
                        changed |= pack.hashes != old.hashes;
                        state.packs.insert(id.into(), pack);
                    }
                    Err(e) => state.packs.entry(id.into()).or_default().error = e,
                }
                save(root, &state)?;
                for hash in old.hashes {
                    if !hash.is_empty() && !state.packs.values().any(|r| r.hashes.contains(&hash)) {
                        let _ = fs::remove_file(path(root, &hash));
                    }
                }
            }
        }
    }
    Ok(json!({"sources":SOURCES,"state":state,"changed":changed}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schedule_and_integrity() {
        let root = super::super::tests::test_dir();
        let v = manage(
            &root,
            "save_feeds",
            Some(vec!["ru".into(), "not-a-repo".into()]),
            Some(false),
        )
        .unwrap();
        assert_eq!(v["state"]["selected"], json!(["ru"]));
        let v = manage(&root, "due_feeds", None, None).unwrap();
        assert_eq!(v["state"]["attempt"], 0);
        let mut state = read(&root).unwrap();
        state.attempt = now();
        state.auto = true;
        save(&root, &state).unwrap();
        assert_eq!(
            manage(&root, "due_feeds", None, None).unwrap()["changed"],
            false
        );
        let mut data = [vec![], vec![]];
        sing(
            &mut data,
            "demo",
            br#"{"rules":[{"domain_suffix":["example.org"],"ip_cidr":["192.0.2.0/24"]}]}"#,
        )
        .unwrap();
        let mut record = Record::default();
        for (i, d) in data.iter().enumerate() {
            record.hashes[i] = release::hash(d);
            release::save(&path(&root, &record.hashes[i]), d).unwrap();
        }
        state.packs.insert("ru".into(), record.clone());
        for i in [0, 1] {
            assert!(
                build(&root, &state, i)
                    .unwrap()
                    .groups
                    .contains_key("ru-demo")
            )
        }
        release::save(&path(&root, &record.hashes[0]), b"corrupt").unwrap();
        assert!(build(&root, &state, 0).is_err());
    }
    #[test]
    #[ignore = "live GitHub"]
    fn live_feeds() {
        let root = std::env::temp_dir().join("zm-live-feeds-check");
        let s = manage(
            &root,
            "update_feeds",
            Some(SOURCES.iter().map(|(k, _)| k.to_string()).collect()),
            Some(true),
        )
        .unwrap();
        for (k, v) in s["state"]["packs"].as_object().unwrap() {
            eprintln!("{k}: {} {}", v["version"], v["error"])
        }
        for (k, v) in s["state"]["packs"].as_object().unwrap() {
            assert_eq!(v["error"], "", "{k}")
        }
        sync(&root).unwrap();
        let p=serde_json::from_value(json!({"name":"Check","port":0,"tun":false,"strategy":"General","fallback":"direct","rules":[{"enabled":true,"name":"Domains","kind":"geosite","values":"discord\nvernette-roblox\nru-ru-blocked\nrefilter-refilter\nitdog-inside","target":"block"},{"enabled":true,"name":"IP","kind":"geoip","values":"ru-ru-blocked\nrefilter-refilter\nvernette-discord","target":"direct"}]})).unwrap();
        super::super::router::verify(&root, &p, &super::super::Library::default()).unwrap();
        eprintln!(
            "{} {} groups",
            geo::codes(false).unwrap().len(),
            geo::codes(true).unwrap().len()
        );
        for ip in [false, true] {
            eprintln!(
                "Tag check {:?}",
                geo::codes(ip)
                    .unwrap()
                    .into_iter()
                    .filter(|k| k.starts_with("refilter-") || k.starts_with("ru-ru-"))
                    .collect::<Vec<_>>()
            )
        }
    }
}
