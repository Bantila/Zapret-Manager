use crate::Result;
use std::{
    env, fs,
    io::{self, Write},
    mem::{size_of, zeroed},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    ptr::null,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
    System::{Diagnostics::ToolHelp::*, JobObjects::*, Threading::CREATE_NO_WINDOW},
    UI::Shell::{IsUserAnAdmin, ShellExecuteW},
};

use crate::{
    filters::{Filters, Runtime},
    release,
};

pub fn names() -> Vec<&'static str> {
    release::current()
        .profiles
        .iter()
        .map(|p| p.0.as_str())
        .collect()
}
pub fn admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}
pub fn elevate(action: &str, id: usize, full: bool) -> Result<()> {
    let path = env::current_exe().map_err(|e| e.to_string())?;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<_>>();
    let op = wide("runas".as_ref());
    let file = wide(path.as_os_str());
    let params = wide(format!("--resume {action} {id} {full} {}", release::current().tag).as_ref());
    let ok = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            null(),
            1,
        )
    } as usize;
    if ok <= 32 {
        Err("Повышение прав отменено или недоступно.".into())
    } else {
        Ok(())
    }
}

pub fn conflict(own: Option<u32>) -> Result<bool> {
    // Compare PIDs only. Never open or terminate processes belonging to another launcher.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error().to_string());
        }
        let _guard = OwnedHandle::from_raw_handle(snap);
        let mut p: PROCESSENTRY32W = zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut p);
        while more != 0 {
            let n = p
                .szExeFile
                .iter()
                .position(|&x| x == 0)
                .unwrap_or(p.szExeFile.len());
            let name = String::from_utf16_lossy(&p.szExeFile[..n]).to_ascii_lowercase();
            if Some(p.th32ProcessID) != own && matches!(name.as_str(), "winws.exe" | "winws2.exe") {
                return Ok(true);
            }
            more = Process32NextW(snap, &mut p);
        }
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
            return Err(err.to_string());
        }
    }
    Ok(false)
}

#[cfg(test)]
fn args(id: usize) -> Result<Vec<String>> {
    release::current()
        .profiles
        .get(id)
        .map(|p| p.1.clone())
        .ok_or("Неизвестная стратегия".into())
}
pub fn parse_args(template: &str, service: &str, filters: &Filters) -> Result<Vec<String>> {
    let setting = |key: &str| {
        service
            .lines()
            .find_map(|line| {
                line.trim()
                    .strip_prefix(key)
                    .and_then(|s| s.strip_suffix('"'))
                    .filter(|s| !s.is_empty())
            })
            .ok_or("Нет параметров YouTube WS")
    };
    let (ws_options, ws_profile) = if filters.ws == "disabled" {
        (String::new(), String::new())
    } else {
        let prefix = format!("call :youtube_ws_mode {} \"", filters.ws);
        let mode = setting(&prefix)?;
        let (actions, extra) = mode.split_once("\" \"").unwrap_or((mode, ""));
        (
            format!("{} {}", setting("set \"YoutubeWSOptions=")?, extra),
            setting("set \"YoutubeWSProfile=")?.replace("%YoutubeWSActions%", actions),
        )
    };
    let (tcp, udp) = filters.ports();
    let (_, line) = template
        .split_once("\"%BIN%winws2.exe\"")
        .ok_or("Неверный формат профиля")?;
    let line = line
        .replace("%LUA%", r"..\lua\")
        .replace("%LISTS%", r"..\lists\")
        .replace("%GameFilterTCP%", tcp)
        .replace("%GameFilterUDP%", udp)
        .replace("%YoutubeWSOptions%", &ws_options)
        .replace("%YoutubeWSProfile%", &ws_profile);
    let mut quoted = false;
    let mut token = String::new();
    let mut args = Vec::new();
    for c in line.chars().chain([' ']) {
        match c {
            '"' => quoted = !quoted,
            '^' if !quoted => (),
            x if x.is_whitespace() && !quoted => {
                if !token.is_empty() {
                    if !token.starts_with("--") || token.contains('%') {
                        return Err(format!("Неизвестный параметр {token}"));
                    }
                    args.push(std::mem::take(&mut token));
                }
            }
            x => token.push(x),
        }
    }
    if quoted || args.is_empty() {
        return Err("Неполный профиль".into());
    }
    Ok(args)
}
pub const USERS: &[(&str, &[u8])] = &[
    (r"lists\list-general-user.txt", b"domain.example.abc\n"),
    (r"lists\list-exclude-user.txt", b"domain.example.abc\n"),
    (r"lists\ipset-exclude-user.txt", b"203.0.113.113/32\n"),
];
pub fn materialize(root: &Path, bundle: &release::Bundle) -> Result<()> {
    for (path, data) in bundle
        .files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .chain(USERS.iter().copied())
    {
        let file = root.join(path);
        let write = || -> io::Result<()> {
            fs::create_dir_all(file.parent().unwrap())?;
            if !file.try_exists()? {
                let mut out = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&file)?;
                out.write_all(data)?;
            }
            if fs::read(&file)? != data {
                return Err(io::Error::other(
                    "Файл отличается от комплекта Flowseal. Проверьте папку движка.",
                ));
            }
            Ok(())
        };
        write().map_err(|e| format!("{} — {e}", file.display()))?;
    }
    Ok(())
}
#[cfg(test)]
pub fn prepare() -> Result<PathBuf> {
    install(release::current())
}
pub fn install(bundle: &release::Bundle) -> Result<PathBuf> {
    if !admin() {
        return Err("Для WinDivert нужны права администратора.".into());
    }
    let root = release::root()?.join(format!("Flowseal-{}", bundle.tag));
    materialize(&root, bundle)?;
    Ok(root.join("bin"))
}

pub(crate) fn bind(child: &Child) -> io::Result<OwnedHandle> {
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let guard = OwnedHandle::from_raw_handle(job);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
            || AssignProcessToJobObject(job, child.as_raw_handle()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(guard)
    }
}
pub struct Engine {
    pub runtime: Runtime,
    pub id: usize,
    child: Child,
    _job: OwnedHandle,
}
impl Engine {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn check(&mut self) -> Result<()> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(s)) => Err(format!(
                "winws2 завершился ({s}). Проверьте WinDivert и журнал защиты Windows."
            )),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn launch(runtime: &Runtime, id: usize) -> Result<Self> {
        let bin = &runtime.bin;
        if conflict(None)? {
            return Err("Уже работает другой экземпляр Zapret.".into());
        }
        let mut child = Command::new(bin.join("winws2.exe"))
            .args(runtime.args(id)?)
            .current_dir(bin)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Не удалось запустить winws2 — {e}"))?;
        let job = bind(&child).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            e.to_string()
        })?;
        let mut engine = Self {
            runtime: runtime.clone(),
            id,
            child,
            _job: job,
        };
        thread::sleep(Duration::from_millis(850));
        engine.check()?;
        Ok(engine)
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_profiles_are_self_contained() {
        assert_eq!(names().len(), 24);
        assert!(args(24).is_err());
        for i in 0..24 {
            let a = args(i).unwrap();
            assert!(a[0].starts_with("--wf-tcp-out="));
            assert!(a.contains(&"--name=GooglevideoWS".into()));
            assert!(a.iter().any(|x| x.starts_with("--lua-desync=")));
            for arg in a {
                if let Some((_, path)) = arg.split_once(r"..\") {
                    assert!(
                        release::current().files.iter().any(|p| p.0 == path)
                            || USERS.iter().any(|p| p.0 == path),
                        "{arg}"
                    );
                }
            }
        }
        assert!(args(0).unwrap().contains(&"--name=Discord Voice".into()));
    }
    #[test]
    fn check_bundle_integrity() {
        let root = env::temp_dir().join(format!("zm-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        materialize(&root, release::current()).unwrap();
        materialize(&root, release::current()).unwrap();
        fs::write(root.join(r"lists\list-google.txt"), "test").unwrap();
        assert!(materialize(&root, release::current()).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn job_stops_child() {
        let mut child = Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let job = bind(&child).unwrap();
        assert!(child.try_wait().unwrap().is_none());
        thread::sleep(Duration::from_millis(150));
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        for _ in 0..40 {
            if child.try_wait().unwrap().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        panic!("child still alive after closing job");
    }
    #[test]
    #[ignore = "requires administrator privileges"]
    fn validate_with_winws2() {
        let bin = prepare().unwrap();
        let mut report = fs::File::create(bin.parent().unwrap().join("validation.log")).unwrap();
        let mut successes = 0;
        for i in 0..24 {
            let argv = args(i).unwrap();
            let check = |params: &[String]| {
                Command::new(bin.join("winws2.exe"))
                    .arg("--dry-run")
                    .args(params)
                    .current_dir(&bin)
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .unwrap()
            };
            let res = check(&argv);
            writeln!(report, "{} — {}", names()[i], res.status).unwrap();
            if res.status.success() {
                successes += 1;
                continue;
            }
            writeln!(report, "{res:?}").unwrap();
        }
        assert_eq!(successes, 24);
    }
}
