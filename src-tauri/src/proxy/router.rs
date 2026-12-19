use super::{Core, Library, Node, geo, routes::Profile, runtime};
use crate::{Result, engine, filters, now};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    env, fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    os::windows::{io::OwnedHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

// Fixed, read-only queries. User input is never interpolated into a shell.
pub(super) fn query(script: &str) -> Result<Value> {
    let shell = PathBuf::from(env::var_os("SystemRoot").ok_or("Нет SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let result=Command::new(shell).creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile","-NonInteractive","-STA","-Command",&format!("[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);$ErrorActionPreference='Stop';{script}")])
        .output().map_err(|e|e.to_string())?;
    if !result.status.success() {
        return Err("Не удалось проверить параметры Windows".into());
    }
    serde_json::from_slice(&result.stdout)
        .map_err(|_| "Не удалось получить сведения Windows".into())
}
pub fn apps() -> Result<Value> {
    query(
        r#"$items=@(Get-Process | Where-Object {$_.Path} | Select-Object -ExpandProperty Path -Unique | Sort-Object);ConvertTo-Json -Compress -InputObject $items"#,
    )
}
pub fn network() -> Result<Value> {
    query(
        r#"
    $routes=@(Get-NetRoute -PolicyStore ActiveStore)
    $default=$routes | Where-Object DestinationPrefix -eq '0.0.0.0/0' | Sort-Object { $_.InterfaceMetric + $_.RouteMetric } | Select-Object -First 1
    $tunnels=@(Get-NetAdapter -IncludeHidden | Where-Object { $_.Status -eq 'Up' -and ($_.InterfaceDescription -match 'wintun|wireguard|sing-tun|tap-windows|tun adapter' -or $_.Name -match '(^|[-_ ])tun($|[-_ ])|^throne-tun$|^ZMRoute$') } | Select-Object -ExpandProperty Name)
    $split=@($routes | Where-Object { $_.DestinationPrefix -match '^[0-9a-f:.]+/[1-4]$' -and $_.DestinationPrefix -notmatch '^(224\.|ff|240\.)' -and $_.InterfaceAlias -ne $default.InterfaceAlias } | Select-Object -ExpandProperty InterfaceAlias)
    $weak=@(Get-NetIPInterface | Where-Object { $_.InterfaceIndex -eq $default.InterfaceIndex -and ($_.WeakHostSend -eq 'Enabled' -or $_.Forwarding -eq 'Enabled') } | ForEach-Object { 'Forwarding / WeakHostSend (' + $_.InterfaceAlias + ')' })
    $conflicts=@(($tunnels+$split+$weak) | Sort-Object -Unique)
    [pscustomobject]@{adapter=[string]$default.InterfaceAlias;conflicts=$conflicts} | ConvertTo-Json -Compress
    "#,
    )
}

fn native(n: &Node) -> Option<Value> {
    let x = &n.outbound;
    if matches!(n.core, Core::Xray) {
        return Some(x.clone());
    }
    // Only convert losslessly representable profiles. Preserve plugin, TLS and
    // transport options by leaving the other nodes with their original core.
    let fields = x.as_object()?;
    let simple = |allowed: &[&str]| {
        fields.keys().all(|k| {
            matches!(k.as_str(), "name" | "type" | "server" | "port" | "udp")
                || allowed.contains(&k.as_str())
        })
    };
    if x["udp"] == false {
        return None;
    }
    match x["type"].as_str()? {
        "ss" if simple(&["cipher", "password"])
            && matches!(
                x["cipher"].as_str()?,
                "aes-128-gcm"
                    | "aes-256-gcm"
                    | "chacha20-ietf-poly1305"
                    | "2022-blake3-aes-128-gcm"
                    | "2022-blake3-aes-256-gcm"
                    | "2022-blake3-chacha20-poly1305"
            ) =>
        {
            Some(
                json!({"protocol":"shadowsocks","settings":{"address":n.host,"port":n.port,"method":x["cipher"],"password":x["password"]}}),
            )
        }
        "socks5" if simple(&["username", "password"]) => Some(
            json!({"protocol":"socks","settings":{"address":n.host,"port":n.port,"user":x["username"],"pass":x["password"]}}),
        ),
        "hysteria2"
            if simple(&[
                "sni",
                "password",
                "skip-cert-verify",
                "alpn",
                "obfs",
                "obfs-password",
            ]) && x["skip-cert-verify"] != true
                && (x["obfs"].is_null() || x["obfs"] == "salamander") =>
        {
            let mut stream = json!({"network":"hysteria","security":"tls","tlsSettings":{"serverName":x["sni"],"alpn":x["alpn"]},"hysteriaSettings":{"version":2,"auth":x["password"]}});
            if x["obfs"] == "salamander" {
                stream["finalmask"] = json!({"udp":[{"type":"salamander","settings":{"password":x["obfs-password"]}}]})
            }
            Some(
                json!({"protocol":"hysteria","settings":{"version":2,"address":n.host,"port":n.port},"streamSettings":stream}),
            )
        }
        _ => None,
    }
}
pub fn preferred(n: &Node) -> Core {
    if native(n).is_some() {
        Core::Xray
    } else {
        Core::Mihomo
    }
}

type Log = Arc<Mutex<VecDeque<(u64, String)>>>;
struct Process {
    child: Child,
    _job: OwnedHandle,
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Process {
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Router,
    Mihomo,
    Zapret,
}
struct Task {
    role: Role,
    config: Value,
    port: u16,
    reservation: Option<TcpListener>,
}
fn reserve(port: u16) -> Result<TcpListener> {
    TcpListener::bind(("127.0.0.1", port))
        .map_err(|_| format!("Локальный порт {port} занят или недоступен"))
}
fn socks(port: u16) -> Value {
    json!({"tag":"local","listen":"127.0.0.1","protocol":"socks","port":port,
    "settings":{"auth":"noauth","udp":true,"ip":"127.0.0.1"}})
}
fn direct() -> Value {
    json!({"protocol":"freedom","tag":"direct","settings":{"finalRules":[{"action":"allow"}]}})
}
fn helper(n: Option<&Node>, interface: &str) -> Result<(Task, Value)> {
    let listener = reserve(0)?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let pass = uuid::Uuid::new_v4().simple().to_string();
    let (role, config) = if let Some(n) = n {
        let mut cfg = n.config(port);
        cfg["authentication"] = json!([format!("router:{pass}")]);
        if !interface.is_empty() {
            cfg["interface-name"] = json!(interface)
        }
        (Role::Mihomo, cfg)
    } else {
        let mut inbound = socks(port);
        inbound["settings"]["auth"] = json!("password");
        inbound["settings"]["accounts"] = json!([{"user":"router","pass":pass}]);
        let mut out = direct();
        if !interface.is_empty() {
            out["streamSettings"] = json!({"sockopt":{"interface":interface}})
        }
        (
            Role::Zapret,
            json!({"log":{"loglevel":"none"},"inbounds":[inbound],"outbounds":[out]}),
        )
    };
    let link = json!({"protocol":"socks","settings":{"address":"127.0.0.1","port":port,"user":"router","pass":pass}});
    Ok((
        Task {
            role,
            config,
            port,
            reservation: Some(listener),
        },
        link,
    ))
}
struct Plan {
    tasks: Vec<Task>,
    zapret: bool,
    warnings: Vec<String>,
}
#[test]
fn routing_isolated_exit_without_driver() {
    let dir = super::tests::test_dir();
    let local = reserve(0).unwrap();
    let port = local.local_addr().unwrap().port();
    let (mut helper, link) = helper(None, "").unwrap();
    let mut main = Task {
        role: Role::Router,
        port,
        reservation: Some(local),
        config: json!({"inbounds":[socks(port)],"outbounds":[link]}),
    };
    let _exit = helper.start(&dir, None).unwrap();
    let _router = main.start(&dir, None).unwrap();
    super::tests::echo(port);
}
fn plan(p: &Profile, db: &Library, interface: &str) -> Result<Plan> {
    let mut tasks = Vec::new();
    let mut seen = HashSet::new();
    let mut warnings = vec![];
    let mut zapret = false;
    let mut out = vec![direct(), json!({"protocol":"blackhole","tag":"block"})];
    for key in p.targets(true) {
        if matches!(key, "block" | "direct") || !seen.insert(key) {
            continue;
        }
        let mut route = if key == "zapret" {
            zapret = true;
            let (task, link) = helper(None, interface)?;
            tasks.push(task);
            link
        } else if let Some(node) = db
            .sources
            .iter()
            .flat_map(|s| &s.nodes)
            .find(|n| n.key == key)
        {
            if node.transport.contains("без проверки TLS") {
                warnings.push(format!("{} — проверка TLS выключена", node.name))
            }
            if let Some(native) = native(node) {
                native
            } else {
                let (task, link) = helper(Some(node), interface)?;
                tasks.push(task);
                link
            }
        } else {
            warnings.push("Сервер удалён или изменился. Связанный трафик блокируется.".to_owned());
            json!({"protocol":"blackhole"})
        };
        route["tag"] = json!(key);
        out.push(route)
    }
    if tasks.len() > 16 {
        return Err("В профиле больше 16 вспомогательных процессов".into());
    }
    let mut rules = Vec::new();
    for (i, r) in p.rules.iter().enumerate().filter(|(_, r)| r.enabled) {
        let mut v = r.compile()?;
        v["ruleTag"] = json!(format!("rule-{}", i + 1));
        rules.push(v)
    }
    rules.push(
        json!({"type":"field","network":"tcp,udp","outboundTag":p.fallback,"ruleTag":"default"}),
    );
    let listener = reserve(if p.tun { 0 } else { p.port })?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let mut local = socks(port);
    let sniff = json!({"enabled":true,"destOverride":["http","tls","quic"],"routeOnly":true});
    local["sniffing"] = sniff.clone();
    let mut inbound = vec![];
    if p.tun {
        // A private readiness listener. Never expose a second open proxy in TUN mode.
        local["settings"]["auth"] = json!("password");
        local["settings"]["accounts"] =
            json!([{"user":"health","pass":uuid::Uuid::new_v4().to_string()}]);
        inbound.push(
            json!({"protocol":"tun","tag":"tun","settings":{"name":"ZMRoute",
            "gateway":["172.30.251.1/30","fd8a:77a1:110::1/126"],
            "autoSystemRoutingTable":["0.0.0.0/1","128.0.0.0/1","::/1","8000::/1"],
            "autoOutboundsInterface":if interface.is_empty(){"auto"}else{interface}
        },"sniffing":sniff}),
        );
    }
    inbound.push(local);
    let config = json!({"log":{"loglevel":"warning","access":""},"inbounds":inbound,"outbounds":out,
        "routing":{"domainStrategy":"AsIs","rules":rules}});
    tasks.push(Task {
        role: Role::Router,
        config,
        port,
        reservation: Some(listener),
    });
    Ok(Plan {
        tasks,
        zapret,
        warnings,
    })
}

impl Task {
    fn command(&self, root: &Path) -> Result<Command> {
        if self.role == Role::Mihomo {
            return Core::Mihomo.command(root);
        }
        if self.role == Role::Router {
            let mut cmd = Core::Xray.command(root)?;
            let assets = geo::folder(cmd.get_current_dir().unwrap());
            cmd.env("xray.location.asset", assets);
            return Ok(cmd);
        }
        // winws2 identifies the exit by executable name. Never give the main
        // router, its DIRECT outbound, or a VPN server this executable name.
        let path = Core::Xray.install(root)?;
        let dir = path.parent().unwrap();
        geo::ensure(
            dir,
            "zm-zapret.exe",
            &fs::read(path.as_path()).map_err(|e| e.to_string())?,
        )?;
        let mut cmd = Command::new(dir.join("zm-zapret.exe"));
        cmd.current_dir(dir)
            .args(["run", "-config", "stdin:"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Ok(cmd)
    }
    fn spawn(&self, root: &Path, test: bool, log: Option<Log>) -> Result<Process> {
        let mut cmd = self.command(root)?;
        if test {
            cmd.arg(if self.role == Role::Mihomo {
                "-t"
            } else {
                "-test"
            });
        }
        if log.is_some() {
            cmd.stdout(Stdio::piped());
        }
        let mut child = cmd.spawn().map_err(|e| format!("{:?} — {e}", self.role))?;
        let job = engine::bind(&child).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            e.to_string()
        })?;
        let mut proc = Process { child, _job: job };
        if let Some(log) = log {
            let stdout = proc.child.stdout.take().unwrap();
            thread::spawn(move || {
                for line in BufReader::new(stdout)
                    .lines()
                    .map_while(std::result::Result::ok)
                {
                    // Store only accepted destination and outbound, no raw core messages.
                    if let Some((_, tail)) = line.split_once(" accepted ")
                        && let Some((dest, tags)) = tail.split_once(" [")
                        && let Some((_, tag)) =
                            tags.split_once("-> ").or_else(|| tags.split_once(">> "))
                    {
                        let tag = tag.split(']').next().unwrap_or("");
                        if !matches!(tag, "direct" | "block" | "zapret")
                            && uuid::Uuid::parse_str(tag).is_err()
                        {
                            continue;
                        }
                        let mut q = log.lock().unwrap();
                        if q.len() >= 60 {
                            q.pop_back();
                        }
                        q.push_front((
                            now(),
                            format!("{} → {tag}", dest.chars().take(256).collect::<String>()),
                        ));
                    }
                }
            });
        }
        let mut stdin = proc.child.stdin.take().ok_or("Нет входного канала")?;
        serde_json::to_writer(&mut stdin, &self.config)
            .and_then(|_| stdin.flush().map_err(serde_json::Error::io))
            .map_err(|_| "Ядро не приняло конфигурацию")?;
        drop(stdin);
        Ok(proc)
    }
    fn validate(&self, root: &Path) -> Result<()> {
        let mut proc = self.spawn(root, true, None)?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            if let Some(code) = proc.child.try_wait().map_err(|e| e.to_string())? {
                return if code.success() {
                    Ok(())
                } else {
                    Err(format!(
                        "{:?} отклонил конфигурацию. Проверьте узлы и правила.",
                        self.role
                    ))
                };
            }
            thread::sleep(Duration::from_millis(30))
        }
        Err("Истекло время проверки ядра".into())
    }
    fn start(&mut self, root: &Path, log: Option<Log>) -> Result<Process> {
        drop(self.reservation.take());
        let mut proc = self.spawn(root, false, log)?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) {
            if !proc.alive() {
                return Err(format!(
                    "Не запустился процесс {:?}. Проверьте интерфейс, порты и настройки.",
                    self.role
                ));
            }
            if TcpStream::connect_timeout(
                &([127, 0, 0, 1], self.port).into(),
                Duration::from_millis(100),
            )
            .is_ok()
            {
                return Ok(proc);
            }
            thread::sleep(Duration::from_millis(50))
        }
        Err("Истекло время запуска маршрутизатора".into())
    }
}
fn validate(root: &Path, p: &Profile, plan: &Plan) -> Result<()> {
    let path = Core::Xray.install(root)?;
    geo::install(path.parent().unwrap(), p.tun)?;
    for task in &plan.tasks {
        task.validate(root)?
    }
    if plan.zapret
        && !filters::routed_bundle()?
            .profiles
            .iter()
            .any(|(name, _)| name == &p.strategy)
    {
        return Err("Неизвестная стратегия Zapret".into());
    }
    Ok(())
}
pub fn verify(root: &Path, p: &Profile, db: &Library) -> Result<Value> {
    let plan = plan(p, db, "")?;
    validate(root, p, &plan)?;
    Ok(json!({"warnings":plan.warnings,"cores":plan.tasks.len()}))
}
pub(super) struct Session {
    router: Process,
    helpers: Vec<Process>,
    zapret: Option<engine::Engine>,
    log: Log,
    profile: String,
    port: u16,
    tun: bool,
    warnings: Vec<String>,
}
impl Session {
    pub fn alive(&mut self) -> bool {
        self.router.alive()
            && self.helpers.iter_mut().all(Process::alive)
            && self.zapret.as_mut().is_none_or(|z| z.check().is_ok())
    }
    pub fn status(&self) -> Value {
        let events = self.log.lock().unwrap();
        json!({"profile":self.profile,"tun":self.tun,"port":self.port,"events":*events,"warnings":self.warnings,"zapret":self.zapret.is_some()})
    }
}
fn isolated_engine(name: &str) -> Result<engine::Engine> {
    let bundle = filters::routed_bundle()?;
    let id = bundle
        .profiles
        .iter()
        .position(|(n, _)| n == name)
        .ok_or("Стратегия не найдена")?;
    let runtime = filters::install_runtime(bundle)?;
    let status = Command::new(runtime.bin.join("winws2.exe"))
        .arg("--dry-run")
        .args(runtime.args(id)?)
        .current_dir(&runtime.bin)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("winws2 отклонил фильтр процесса. Общая фильтрация не включалась.".into());
    }
    engine::Engine::launch(&runtime, id)
}
pub fn launch(root: &Path, p: &Profile, db: &Library) -> Result<Session> {
    let mut interface = String::new();
    if p.tun {
        let info = network()?;
        if let Some(first) = info["conflicts"].as_array().and_then(|a| a.first()) {
            return Err(format!(
                "Уже активен туннель или пересекающийся маршрут {}. Отключите его в исходном приложении.",
                first.as_str().unwrap_or("")
            ));
        }
        interface = info["adapter"].as_str().unwrap_or("").to_string();
        if interface.is_empty() {
            return Err("Не найден интерфейс подключения к интернету".into());
        }
    }
    let mut plan = plan(p, db, &interface)?;
    if (p.tun || plan.zapret) && !engine::admin() {
        return Err("TUN и Zapret требуют прав администратора".into());
    }
    validate(root, p, &plan)?;
    let mut main = plan.tasks.pop().unwrap();
    let mut helpers = vec![];
    for helper in &mut plan.tasks {
        helpers.push(helper.start(root, None)?)
    }
    let zapret = if plan.zapret {
        Some(isolated_engine(&p.strategy)?)
    } else {
        None
    };
    let log = Log::default();
    let mut router = main.start(root, Some(log.clone()))?;
    if p.tun {
        let routes = query(
            r#"
          $prefixes=@('0.0.0.0/1','128.0.0.0/1','::/1','8000::/1')
          $seen=@(Get-NetRoute -InterfaceAlias 'ZMRoute' -PolicyStore ActiveStore -ErrorAction SilentlyContinue | Select-Object -ExpandProperty DestinationPrefix)
          ConvertTo-Json -InputObject (@($prefixes | Where-Object {$_ -notin $seen}).Count -eq 0)
        "#,
        )?;
        if routes != true || !router.alive() {
            return Err("Не удалось подтвердить маршруты IPv4 и IPv6 через ZMRoute".into());
        }
    }
    if !p.tun && !runtime::ready(p.port) {
        return Err("Ошибка проверки SOCKS5 маршрутизатора".into());
    }
    Ok(Session {
        router,
        helpers,
        zapret,
        log,
        profile: p.name.clone(),
        port: p.port,
        tun: p.tun,
        warnings: plan.warnings,
    })
}
