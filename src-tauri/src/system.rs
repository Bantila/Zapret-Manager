use crate::{
    Result, Shared, engine,
    filters::{self, Filters},
    lock,
    release::{self, Bundle},
};
use serde::Serialize;
use std::{
    env, fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::null,
    thread,
    time::Duration,
};
use tauri::{Manager, State};
use windows_sys::Win32::System::{
    Services::*,
    Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW},
};
use winreg::{RegKey, enums::*};

pub fn list_info(b: &Bundle) -> String {
    match filters::list(b) {
        Ok((data, custom)) => format!(
            "{} сетей · {}",
            data.iter().filter(|&&b| b == b'\n').count() + usize::from(!data.ends_with(b"\n")),
            if custom {
                "обновлено вручную"
            } else {
                "из сборки"
            }
        ),
        Err(e) => e,
    }
}
#[tauri::command]
pub fn configure(state: State<Shared>, mut settings: Filters) -> Result<()> {
    let mut s = lock(&state);
    if !s.view.task.is_empty() {
        return Err("Дождитесь окончания операции".into());
    }
    settings.tcp.retain(|c| c != ' ');
    settings.udp.retain(|c| c != ' ');
    filters::package(&settings)?;
    settings.save()?;
    let mut previous = s.view.filters.clone();
    previous.updates = settings.updates;
    if settings != previous {
        s.view.pending = s.child.is_some();
        s.view.rows.clear();
        s.view.summary.clear();
        s.view.fastest = None;
        s.view.winner = None;
    }
    s.view.filters = settings;
    s.log("Настройки фильтров сохранены".into());
    Ok(())
}
fn windows() -> Result<PathBuf> {
    Ok(PathBuf::from(
        env::var_os("SystemRoot").ok_or("Нет SystemRoot")?,
    ))
}
fn system32(name: &str) -> Result<PathBuf> {
    Ok(windows()?.join("System32").join(name))
}
fn service_state(name: &str) -> Result<u32> {
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Err(io::Error::last_os_error().to_string());
        }
        let svc = OpenServiceW(scm, wide.as_ptr(), SERVICE_QUERY_STATUS);
        let err = io::Error::last_os_error();
        CloseServiceHandle(scm);
        if svc.is_null() {
            return if err.raw_os_error() == Some(1060) {
                Ok(0)
            } else {
                Err(err.to_string())
            };
        }
        let mut status = SERVICE_STATUS::default();
        let ok = QueryServiceStatus(svc, &mut status);
        let err = io::Error::last_os_error();
        CloseServiceHandle(svc);
        if ok == 0 {
            return Err(err.to_string());
        }
        Ok(status.dwCurrentState)
    }
}
fn state_label(state: u32) -> &'static str {
    match state {
        0 => "не установлена",
        SERVICE_STOPPED => "остановлена",
        SERVICE_RUNNING => "работает",
        SERVICE_START_PENDING => "запускается",
        SERVICE_STOP_PENDING => "останавливается",
        _ => "переходное состояние",
    }
}
const KEY: &str = r"SYSTEM\CurrentControlSet\Services\zapret";
const TAG: &str = "zapret-discord-youtube";
fn image() -> Result<String> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(KEY)
        .and_then(|k| k.get_value("ImagePath"))
        .map_err(|e| e.to_string())
}
fn owned() -> bool {
    let Ok(line) = image() else { return false };
    let Ok(root) = release::root() else {
        return false;
    };
    let Some(exe) = line
        .strip_prefix('"')
        .and_then(|p| p.split_once("\" --chdir ").map(|p| Path::new(p.0)))
    else {
        return false;
    };
    exe.starts_with(&root)
        && exe.ends_with(r"bin\winws2.exe")
        && exe.parent().and_then(Path::parent).and_then(Path::parent) == Some(&root)
}
pub fn running() -> bool {
    owned() && service_state("zapret") == Ok(SERVICE_RUNNING)
}
fn driver_path_is_ours() -> bool {
    let Ok(img) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Services\WinDivert")
        .and_then(|k| k.get_value::<String, _>("ImagePath"))
    else {
        return false;
    };
    let Ok(dir) = release::root() else {
        return false;
    };
    let file = Path::new(img.trim_matches('"').trim_start_matches(r"\??\"));
    file.starts_with(dir)
        && file.ends_with(r"bin\WinDivert64.sys")
        && !file
            .components()
            .any(|c| c == std::path::Component::ParentDir)
}
fn unload() -> Result<String> {
    if engine::conflict(None)? || running() || !driver_path_is_ours() {
        return Err("Драйвер не принадлежит менеджеру или Zapret ещё запущен".into());
    }
    sc(&["stop", "WinDivert"])?;
    for _ in 0..40 {
        if matches!(service_state("WinDivert")?, 0 | SERVICE_STOPPED) {
            return Ok("WinDivert выгружен".into());
        }
        thread::sleep(Duration::from_millis(150))
    }
    Err("Windows не подтвердила выгрузку WinDivert".into())
}
#[derive(Serialize, Default)]
pub struct Report {
    state: u32,
    owned: bool,
    profile: String,
    driver: String,
    can_unload: bool,
    text: String,
}
fn status() -> Result<Report> {
    Ok(Report {
        state: service_state("zapret")?,
        owned: owned(),
        profile: RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(KEY)
            .and_then(|k| k.get_value(TAG))
            .unwrap_or_default(),
        driver: state_label(service_state("WinDivert")?).into(),
        can_unload: driver_path_is_ours()
            && service_state("WinDivert") == Ok(SERVICE_RUNNING)
            && !engine::conflict(None)?,
        text: String::new(),
    })
}
fn sc(args: &[&str]) -> Result<()> {
    let out = Command::new(system32("sc.exe")?)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Команда sc {} завершилась с кодом {}.",
            args[0], out.status
        ))
    }
}
fn wait_for(state: u32) -> Result<()> {
    for _ in 0..60 {
        if service_state("zapret")? == state {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150))
    }
    Err("Служба не перешла в ожидаемое состояние за 9 секунд".into())
}
fn stop() -> Result<()> {
    if service_state("zapret")? != SERVICE_STOPPED {
        sc(&["stop", "zapret"])?;
        wait_for(SERVICE_STOPPED)?
    }
    Ok(())
}
fn start() -> Result<()> {
    sc(&["start", "zapret"])?;
    wait_for(SERVICE_RUNNING)
}
fn record(profile: &str) -> Result<()> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(KEY, KEY_SET_VALUE)
        .and_then(|k| k.set_value(TAG, &profile))
        .map_err(|e| e.to_string())
}
fn command(bin: &Path, argv: &[String]) -> Result<String> {
    let mut line = format!("\"{}\" --chdir", bin.join("winws2.exe").display());
    for a in argv {
        if a.contains(['"', '\r', '\n', '\0']) || a.ends_with('\\') {
            return Err("Недопустимый параметр службы".into());
        }
        line.push_str(&format!(" \"{a}\""));
    }
    Ok(line)
}
fn manage(action: &str, id: usize, f: &Filters) -> Result<String> {
    let report = status()?;
    let exists = report.state != 0;
    if exists && !report.owned {
        return Err("Эта служба установлена другой программой. Используйте её собственное меню для удаления.".into());
    }
    if action != "install" && !exists {
        return Err("Служба отсутствует".into());
    }
    match action {
        "remove" => {
            stop()?;
            sc(&["delete", "zapret"])?;
            wait_for(0)?;
            return Ok("Служба удалена".into());
        }
        "stop_service" => {
            stop()?;
            return Ok("Служба остановлена".into());
        }
        "start_service" => {
            if engine::conflict(None)? {
                return Err("Уже работает экземпляр Zapret".into());
            }
            start()?;
            return Ok("Служба запущена".into());
        }
        "install" => (),
        _ => return Err("Нет такой операции".into()),
    }
    let runtime = filters::prepare(f)?;
    let args = runtime.args(id)?;
    let line = command(&runtime.bin, args)?;
    let old = if exists { Some(image()?) } else { None };
    let test = Command::new(runtime.bin.join("winws2.exe"))
        .args(["--dry-run", "--chdir"])
        .args(args)
        .current_dir(&runtime.bin)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !test.status.success() {
        return Err(format!(
            "Стратегия не прошла проверку службы ({})",
            test.status
        ));
    }
    let running = report.state == SERVICE_RUNNING;
    if exists {
        stop()?
    }
    let mut changed = false;
    let apply = (|| -> Result<()> {
        if engine::conflict(None)? {
            return Err("Сначала остановите другой экземпляр Zapret".into());
        }
        sc(&[
            if exists { "config" } else { "create" },
            "zapret",
            "binPath=",
            &line,
            "start=",
            "auto",
        ])?;
        changed = true;
        record(engine::names()[id])?;
        start()
    })();
    if let Err(e) = apply {
        let rollback = (|| -> Result<()> {
            if changed {
                stop()?;
                if let Some(old) = old {
                    sc(&["config", "zapret", "binPath=", &old])?;
                    record(&report.profile)?
                } else {
                    sc(&["delete", "zapret"])?
                }
            }
            if running {
                start()?
            }
            Ok(())
        })();
        return match rollback {
            Ok(()) => Err(e),
            Err(err) => Err(format!("{e} Ошибка восстановления — {err}")),
        };
    }
    Ok("Стратегия установлена и запущена как служба Windows".into())
}

fn hosts_path() -> Result<PathBuf> {
    system32(r"drivers\etc\hosts")
}
fn hosts() -> Result<String> {
    let data = release::fetch(
        "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/refs/heads/main/.service/hosts",
        "15",
    )?;
    let source = String::from_utf8(data).map_err(|e| e.to_string())?;
    let existing = fs::read(hosts_path()?).map_err(|e| e.to_string())?;
    let installed = String::from_utf8_lossy(&existing);
    let mut missing = Vec::new();
    for line in source
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let items: Vec<_> = line.split_whitespace().collect();
        if items.len() != 2
            || items[0].parse::<std::net::IpAddr>().is_err()
            || !items[1]
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return Err("Некорректная запись в hosts Flowseal".into());
        }
        if !installed.lines().any(|l| {
            l.split('#')
                .next()
                .unwrap_or("")
                .split_whitespace()
                .eq(items.iter().copied())
        }) {
            missing.push(line)
        }
    }
    Ok(missing.join("\r\n"))
}
fn diagnostics() -> Result<String> {
    let mut lines = vec![];
    for name in [
        "zapret",
        "WinDivert",
        "WinDivert14",
        "BFE",
        "AdguardSvc",
        "TracSrvWrapper",
        "EPWD",
        "GoodbyeDPI",
    ] {
        lines.push(format!(
            "{name} — {}",
            service_state(name)
                .map(state_label)
                .unwrap_or("нет доступа")
        ));
    }
    let proxy = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .and_then(|k| k.get_value::<u32, _>("ProxyEnable"))
        .unwrap_or_default();
    lines.push(format!(
        "Системный прокси — {}",
        if proxy != 0 {
            "включён"
        } else {
            "выключен"
        }
    ));
    let svc = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Services")
        .map_err(|e| e.to_string())?;
    for name in svc.enum_keys().flatten() {
        if ["vpn", "killer", "smartbyte", "intelconnectivity"]
            .iter()
            .any(|p| name.to_lowercase().contains(p))
            && service_state(&name) == Ok(SERVICE_RUNNING)
        {
            lines.push(format!("Активна служба {name}"))
        }
    }
    if let Ok(data) = fs::read(hosts_path()?) {
        let n = String::from_utf8_lossy(&data)
            .lines()
            .filter(|l| {
                l.split('#')
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .any(|x| x.ends_with("youtube.com") || x.ends_with("youtu.be"))
            })
            .count();
        lines.push(format!("Записей YouTube в hosts — {n}"));
    }
    lines.push(format!(
        "winws / winws2 — {}",
        if engine::conflict(None)? {
            "обнаружен"
        } else {
            "не запущен"
        }
    ));
    lines.push(format!("Движок — {}", release::root()?.display()));
    Ok(lines.join("\n"))
}
// Provide the official interactive utilities in a separate directory. Scripts never
// share mutable files with a running engine or a registered Windows service.
fn official(f: &Filters, tests: bool) -> Result<String> {
    if engine::conflict(None)? {
        return Err("Перед запуском утилит остановите Zapret.".into());
    }
    let mut bundle = filters::package(f)?;
    let root = release::root()?.join("Tools").join(format!(
        "{}-{}-{}",
        bundle.tag,
        crate::now(),
        std::process::id()
    ));
    fs::create_dir_all(root.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    bundle.files.extend(bundle.utilities.clone());
    bundle
        .files
        .push(("service.bat".into(), bundle.service.as_bytes().to_vec()));
    for (name, template) in &bundle.templates {
        let file = if name == "General" {
            "general.bat".to_string()
        } else {
            format!("general ({name}).bat")
        };
        bundle.files.push((file, template.as_bytes().to_vec()));
    }
    bundle.files.push((
        r"utils\game_filter.enabled".into(),
        format!("mode={}\r\ntcp={}\r\nudp={}\r\n", f.game, f.tcp, f.udp).into_bytes(),
    ));
    bundle.files.push((
        r"utils\youtube_ws.enabled".into(),
        format!("mode={}\r\n", f.ws).into_bytes(),
    ));
    if f.updates {
        bundle.files.push((
            r"utils\check_updates.enabled".into(),
            b"ENABLED\r\n".to_vec(),
        ))
    }
    engine::materialize(&root, &bundle)?;
    let mut cmd = if tests {
        let mut cmd = Command::new(system32(r"WindowsPowerShell\v1.0\powershell.exe")?);
        cmd.args(["-NoProfile", "-NoExit", "-File", r".\utils\test zapret.ps1"]);
        cmd
    } else {
        let mut cmd = Command::new(system32("cmd.exe")?);
        cmd.args(["/d", "/c", "service.bat", "admin"]);
        cmd
    };
    cmd.current_dir(&root)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(format!("Открыта копия Flowseal в {}", root.display()))
}
fn run(action: &str, id: usize, f: &Filters, cache: &Path) -> Result<Report> {
    let text = match action {
        "status" => String::new(),
        "diagnose" => diagnostics()?,
        "hosts" => hosts()?,
        "explore" => {
            Command::new(windows()?.join("explorer.exe"))
                .arg(format!("/select,{}", hosts_path()?.display()))
                .spawn()
                .map_err(|e| e.to_string())?;
            String::new()
        }
        "update" => release::manual(cache)?,
        "ipset" => format!("Загружено сетей — {}", filters::update_list()?),
        _ if !engine::admin() => return Err("Требуются права администратора".into()),
        "unload" => unload()?,
        "install" | "remove" | "start_service" | "stop_service" => manage(action, id, f)?,
        "original" | "tests" => official(f, action == "tests")?,
        _ => return Err("Неизвестный инструмент".into()),
    };
    let mut r = status()?;
    r.text = text;
    Ok(r)
}
#[tauri::command]
pub async fn tool(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    action: String,
    id: usize,
) -> Result<Report> {
    let cache = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("releases");
    let f = {
        let mut s = lock(&state);
        if !s.view.task.is_empty() {
            return Err("Дождитесь окончания операции".into());
        }
        if (s.child.is_some() || s.view.routing)
            && matches!(
                action.as_str(),
                "install" | "start_service" | "tests" | "original"
            )
        {
            return Err("Сначала остановите активную стратегию".into());
        }
        s.view.task = "tool".into();
        s.view.filters.clone()
    };
    let op = action.clone();
    let result = tauri::async_runtime::spawn_blocking(move || run(&op, id, &f, &cache))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    let mut s = lock(&state);
    s.view.task.clear();
    if let Ok(r) = &result {
        if action == "ipset" {
            let mut filters = s.view.filters.clone();
            filters.ipset = "loaded".into();
            filters.save()?;
            s.view.filters = filters;
            s.view.list_info = list_info(release::current());
            s.view.pending = s.child.is_some();
        }
        if action == "update" {
            s.view.update = r.text.clone()
        }
        if action != "status" && action != "hosts" && !r.text.is_empty() {
            s.log(r.text.clone())
        }
    } else if let Err(err) = &result {
        s.log(err.clone())
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_args() {
        let line = command(
            Path::new(r"C:\Program Files\Zapret Manager\bin"),
            &["--name=Discord Voice".into()],
        )
        .unwrap();
        assert_eq!(
            line,
            r#""C:\Program Files\Zapret Manager\bin\winws2.exe" --chdir "--name=Discord Voice""#
        );
        assert!(command(Path::new("x"), &["--name=\"oops".into()]).is_err())
    }
    #[test]
    fn readonly_diagnostics() {
        assert!(diagnostics().unwrap().contains("BFE"));
        status().unwrap();
    }
}
