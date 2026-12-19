use super::{Client, Library, Node, Source, geo, router};
use crate::{Result, Shared, engine, filters, lock, release};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, fs, net::IpAddr, path::Path, sync::Mutex};
use tauri::Manager;

impl Source {
    pub(super) fn reconcile(&mut self, old: &Source) {
        // Reordering and renaming are harmless. Never select a different connection
        // just because its name, index or subscription host happens to match.
        let mut keys = HashMap::new();
        let fingerprint = |n: &Node| release::hash(n.outbound.to_string().as_bytes());
        for n in &old.nodes {
            keys.entry(fingerprint(n))
                .or_insert_with(Vec::new)
                .push(n.key.clone());
        }
        for n in &mut self.nodes {
            if let Some(key) = keys.get_mut(&fingerprint(n)).and_then(Vec::pop)
                && !key.is_empty()
            {
                n.key = key
            }
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Rule {
    pub name: String,
    pub enabled: bool,
    pub kind: String,
    pub values: String,
    pub target: String,
    #[serde(default)]
    pub network: String,
    #[serde(default)]
    pub ports: String,
    #[serde(default)]
    pub app: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Profile {
    pub name: String,
    pub rules: Vec<Rule>,
    pub fallback: String,
    pub strategy: String,
    pub tun: bool,
    pub port: u16,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Book {
    pub selected: usize,
    pub profiles: Vec<Profile>,
}
impl Book {
    pub(super) fn uses(&self, src: &Source) -> bool {
        self.profiles.iter().any(|p| {
            p.targets(false)
                .any(|key| src.nodes.iter().any(|n| n.key == key))
        })
    }
    fn validate(&self) -> Result<&Profile> {
        let selected = self.profiles.get(self.selected).ok_or("Выберите профиль")?;
        if self.profiles.len() > 32 {
            return Err("Максимум 32 профиля".into());
        }
        for p in &self.profiles {
            if p.name.trim().is_empty()
                || p.name.len() > 256
                || p.rules.len() > 300
                || p.port < 1024
            {
                return Err(
                    "Проверьте имя профиля, число правил (до 300) и порт (1024–65535)".into(),
                );
            }
            for (i, r) in p.rules.iter().enumerate() {
                r.compile()
                    .map_err(|e| format!("{} · правило №{} — {e}", p.name, i + 1))?;
            }
            for key in p.targets(false) {
                if !matches!(key, "direct" | "zapret" | "block")
                    && uuid::Uuid::parse_str(key).is_err()
                {
                    return Err("Выберите выход для каждого правила".into());
                }
            }
        }
        Ok(selected)
    }
}
impl Profile {
    pub fn targets(&self, enabled: bool) -> impl Iterator<Item = &str> {
        self.rules
            .iter()
            .filter(move |r| !enabled || r.enabled)
            .map(|r| r.target.as_str())
            .chain([self.fallback.as_str()])
    }
}
fn domain(value: &str) -> Result<String> {
    let s = value.trim();
    let input = if s.contains("://") {
        s.to_owned()
    } else {
        format!("https://{s}")
    };
    let u = url::Url::parse(&input).map_err(|_| "Неверный домен")?;
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some()
    {
        return Err("Укажите домен или HTTP(S) URL без логина".into());
    }
    let host = u
        .domain()
        .ok_or("Для IP выберите тип «IP или подсеть»")?
        .trim_end_matches('.');
    if host.is_empty()
        || host.len() > 253
        || host.split('.').any(|p| {
            p.is_empty()
                || p.len() > 63
                || !p
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        })
    {
        return Err("Проверьте домен. Поддомены включаются без *.".into());
    }
    Ok(host.into())
}
pub(super) fn cidr(value: &str) -> Result<(IpAddr, u8)> {
    let (a, b) = value.split_once('/').unwrap_or((value, ""));
    let ip = a.parse::<IpAddr>().map_err(|_| "Неверный IP-адрес")?;
    let max = if ip.is_ipv4() { 32 } else { 128 };
    let bits = if value.contains('/') {
        b.parse().map_err(|_| "Неверная маска")?
    } else {
        max
    };
    if bits > max {
        return Err("Недопустимая маска сети".into());
    }
    Ok((ip, bits))
}
fn process(s: &str) -> Result<String> {
    let s = s.trim().trim_matches('"').replace('\\', "/");
    if !s.to_ascii_lowercase().ends_with(".exe")
        || s.contains(['*', '?', '\n', '\r'])
        || s.len() > 1024
    {
        return Err("Укажите имя или полный путь к .exe".into());
    }
    Ok(s)
}
impl Rule {
    pub fn compile(&self) -> Result<Value> {
        if self.name.trim().is_empty() || self.name.len() > 256 || self.values.len() > 65536 {
            return Err("Проверьте название и размер списка".into());
        }
        let mut rule = json!({"type":"field","outboundTag":self.target});
        if !self.ports.is_empty() {
            if !filters::ports_valid(&self.ports) {
                return Err("Порты задаются через запятую, например 443,5000-5100".into());
            }
            rule["port"] = json!(self.ports)
        }
        if !self.network.is_empty() {
            if !matches!(self.network.as_str(), "tcp" | "udp") {
                return Err("Неизвестный протокол".into());
            }
            rule["network"] = json!(self.network)
        }
        if !self.app.is_empty() {
            rule["process"] = json!([process(&self.app)?])
        }
        let mut values = vec![];
        let field = match self.kind.as_str() {
            "domain" | "exact" | "geosite" => "domain",
            "ip" | "geoip" => "ip",
            "process" => "process",
            _ => return Err("Неизвестный тип правила".into()),
        };
        for s in self.values.lines().map(str::trim).filter(|s| !s.is_empty()) {
            values.push(match self.kind.as_str() {
                "process" => process(s)?,
                "domain" => format!("domain:{}", domain(s)?),
                "exact" => format!("full:{}", domain(s)?),
                "ip" => {
                    cidr(s)?;
                    s.to_owned()
                }
                kind => {
                    let code = s.to_ascii_lowercase();
                    if !geo::known(kind == "geoip", &code) {
                        return Err(format!("Группа {code} не найдена"));
                    }
                    format!("{kind}:{code}")
                }
            });
        }
        if values.is_empty() {
            return Err("Заполните условие".into());
        }
        rule[field] = json!(values);
        Ok(rule)
    }
}
#[derive(Default, Deserialize)]
struct Probe {
    host: String,
    app: String,
    network: String,
    port: u16,
}
fn check_rule(p: &Profile, q: &Probe) -> Result<Value> {
    let addr = q.host.trim().parse::<IpAddr>().ok();
    let host = if addr.is_none() && !q.host.trim().is_empty() {
        domain(&q.host)?
    } else {
        String::new()
    };
    if addr.is_none() && host.is_empty() && q.app.trim().is_empty() {
        return Err("Укажите адрес или приложение".into());
    }
    let app = q.app.replace('\\', "/");
    for (i, r) in p.rules.iter().enumerate() {
        if !r.enabled || (!r.network.is_empty() && r.network != q.network) {
            continue;
        }
        let v = r.compile()?;
        if !r.ports.is_empty()
            && !r.ports.split(',').any(|range| {
                let (a, b) = range.split_once('-').unwrap_or((range, range));
                (a.parse().unwrap_or(0)..=b.parse().unwrap_or(0)).contains(&q.port)
            })
        {
            continue;
        }
        if let Some(exes) = v["process"].as_array()
            && !exes.iter().any(|exe| {
                let x = exe.as_str().unwrap_or("");
                x == app || (!x.contains('/') && Some(x) == app.rsplit('/').next())
            })
        {
            continue;
        }
        let mut hit = r.kind == "process";
        for val in v["ip"]
            .as_array()
            .or(v["domain"].as_array())
            .into_iter()
            .flatten()
        {
            let s = val.as_str().unwrap_or("");
            hit = match r.kind.as_str() {
                "domain" => geo::suffix(&host, &s[7..]),
                "exact" => host == s[5..],
                "geosite" if !host.is_empty() => geo::matches(&s[8..], &host, None)?,
                "geoip" if addr.is_some() => geo::matches(&s[6..], "", addr)?,
                "ip" => {
                    let (a, b) = cidr(s)?;
                    addr.is_some_and(|ip| geo::contains(a, b, ip))
                }
                _ => false,
            };
            if hit {
                break;
            }
        }
        if hit {
            return Ok(json!({"name":format!("№{} · {}",i+1,r.name),"target":r.target}));
        }
    }
    Ok(json!({"name":"Всё остальное","target":p.fallback}))
}

#[derive(Deserialize)]
pub(crate) struct Request {
    action: String,
    input: Option<String>,
    selection: Option<Vec<String>>,
    auto: Option<bool>,
    book: Option<Book>,
    probe: Option<Probe>,
    #[serde(default)]
    revision: String,
}
fn revision(db: &Library) -> String {
    release::hash(json!(db.routing).to_string().as_bytes())
}
impl Client {
    pub(super) fn route(&mut self, root: &Path, shared: &Shared, r: Request) -> Result<Value> {
        if self.router.as_mut().is_some_and(|s| !s.alive()) {
            self.router = None;
            let mut s = lock(shared);
            s.view.routing = false;
            s.notify("Ядро роутинга завершилось. Режим отключён.".into(), true);
        }
        match r.action.as_str() {
            "stop" => {
                self.router = None;
                let mut s = lock(shared);
                s.view.routing = false;
                s.log("Роутинг остановлен".into());
                return Ok(Value::Null);
            }
            "catalog" => {
                return Ok(json!({"geoip":geo::codes(true)?,"geosite":geo::codes(false)?}));
            }
            "status" => {
                return Ok(self
                    .router
                    .as_ref()
                    .map_or(Value::Null, router::Session::status));
            }
            "test" => {
                return check_rule(
                    r.book.as_ref().ok_or("Нет профиля")?.validate()?,
                    &r.probe.ok_or("Нет данных")?,
                );
            }
            _ => {}
        }
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let guard = fs::File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(root.join("proxy.lock"))
            .map_err(|e| e.to_string())?;
        guard
            .try_lock()
            .map_err(|_| "Другое окно изменяет подписки")?;
        let path = root.join("proxy-v1.dat");
        let mut db = Library::load(&path)?;
        if r.action == "load" {
            let mut changed = false;
            for n in db.sources.iter_mut().flat_map(|s| &mut s.nodes) {
                if n.key.is_empty() {
                    n.key = uuid::Uuid::new_v4().to_string();
                    changed = true;
                }
            }
            if changed {
                db.save(&path)?
            }
            let nodes:Vec<_>=db.sources.iter().flat_map(|s|s.nodes.iter().map(|n|json!({
                "key":n.key,"source":s.name,"name":n.name,"host":n.host,"port":n.port,"protocol":n.protocol,
                "core":router::preferred(n),"transport":n.transport
            }))).collect();
            let strategies: Vec<_> = release::routing_bundle()?
                .profiles
                .into_iter()
                .map(|x| x.0)
                .collect();
            return Ok(
                json!({"book":db.routing,"revision":revision(&db),"nodes":nodes,"strategies":strategies,
                "geosite":geo::codes(false)?,"geoip":geo::codes(true)?,
                "active":self.router.as_ref().map(router::Session::status)}),
            );
        }
        if r.revision != revision(&db) {
            return Err("Профили были изменены в другом окне. Обновите список.".into());
        }
        let book = r.book.ok_or("Нет профиля")?;
        let p = book.validate()?;
        match r.action.as_str() {
            "save" => {
                db.routing = Some(book);
                db.save(&path)?;
                Ok(json!(revision(&db)))
            }
            "verify" => router::verify(root, p, &db),
            "start" => {
                if self.router.is_some() || self.running.as_mut().is_some_and(|s| s.alive()) {
                    return Err("Остановите работающий прокси или роутинг".into());
                }
                if json!(book) != json!(db.routing) {
                    return Err("Сохраните изменения перед запуском".into());
                }
                {
                    let mut s = lock(shared);
                    if !s.view.task.is_empty() || s.child.is_some() || engine::conflict(None)? {
                        return Err("Дождитесь окончания операции и остановите обычный Zapret перед запуском правил".into());
                    }
                    s.view.routing = true;
                }
                match router::launch(root, p, &db) {
                    Ok(session) => {
                        let status = session.status();
                        self.router = Some(session);
                        lock(shared).log("Роутинг Xray запущен".into());
                        Ok(status)
                    }
                    Err(e) => {
                        lock(shared).view.routing = false;
                        Err(e)
                    }
                }
            }
            _ => Err("Неизвестная команда роутинга".into()),
        }
    }
}
#[tauri::command]
pub(crate) async fn route_command(app: tauri::AppHandle, request: Request) -> Result<Value> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("proxy");
    tauri::async_runtime::spawn_blocking(move || {
        match request.action.as_str() {
            "feeds" | "update_feeds" | "due_feeds" | "save_feeds" => {
                return super::feeds::manage(
                    &root,
                    &request.action,
                    request.selection,
                    request.auto,
                );
            }
            "apps" => return router::apps(),
            "browse_exe" => return super::throne::browse(true),
            "throne" | "throne_file" | "throne_text" => {
                return super::throne::profiles(
                    &request.action,
                    request.input.as_deref().unwrap_or(""),
                );
            }
            "network" => return router::network(),
            _ => {}
        }
        let client = app.state::<Mutex<Client>>();
        let mut client = client.try_lock().map_err(|_| "Дождитесь операции прокси")?;
        if request.action == "load" {
            let err = super::feeds::sync(&root).err();
            let mut view = client.route(&root, app.state::<Shared>().inner(), request)?;
            view["catalogError"] = json!(err);
            return Ok(view);
        }
        if !matches!(request.action.as_str(), "status" | "stop") {
            super::feeds::sync(&root)?
        }
        client.route(&root, app.state::<Shared>().inner(), request)
    })
    .await
    .map_err(|_| "Ошибка операции роутинга")?
}
