use super::{Core, Node};
use crate::{Result, engine, release};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Cursor, Read, Write},
    net::{TcpListener, TcpStream},
    os::windows::{io::OwnedHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

impl Core {
    pub(super) fn install(self, data: &Path) -> Result<PathBuf> {
        let (archive, entry, name, sha): (&[u8], _, _, _) = match self {
            Self::Xray => (
                XRAY,
                "xray.exe",
                "xray-26.11.9.exe",
                "1ca7a2cf61ba2c5d20b21a80d405b57933939751081cb289f07bd8ddf7cc3185",
            ),
            Self::Mihomo => (
                include_bytes!("../../../.local/mihomo.zip"),
                "mihomo-windows-amd64-v1.exe",
                "mihomo-1.19.35.exe",
                "91252a65f22b21fe9185872f38b58e793c994bd2a3749df2327612c827eef292",
            ),
        };
        let base = if engine::admin() && !cfg!(test) {
            release::root()?
        } else {
            data.to_owned()
        };
        let path = base.join("cores").join(name);
        if !path.exists() {
            let mut exe = Vec::new();
            zip::ZipArchive::new(Cursor::new(archive))
                .and_then(|mut zip| {
                    zip.by_name(entry)?.read_to_end(&mut exe)?;
                    Ok(())
                })
                .map_err(|_| "Не удалось распаковать ядро")?;
            if release::hash(&exe) != sha {
                return Err("Повреждён встроенный архив".into());
            }
            release::save(&path, &exe)?;
        }
        let bytes = fs::read(&path).map_err(|e| format!("Не удалось прочитать {name} — {e}"))?;
        if release::hash(&bytes) != sha {
            return Err(format!("Не совпадает SHA-256 файла {name}"));
        }
        Ok(path)
    }

    pub(super) fn command(self, data: &Path) -> Result<Command> {
        let exe = self.install(data)?;
        let dir = exe.parent().unwrap();
        let mut cmd = Command::new(&exe);
        cmd.current_dir(dir)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match self {
            Self::Xray => {
                cmd.args(["run", "-config", "stdin:"]);
            }
            Self::Mihomo => {
                cmd.arg("-d").arg(dir).args(["-f", "-"]);
            }
        }
        Ok(cmd)
    }
}
pub(super) const XRAY: &[u8] = include_bytes!("../../../.local/Xray-core.zip");
impl Node {
    pub(super) fn config(&self, port: u16) -> Value {
        match self.core {
            Core::Xray => json!({"log":{"loglevel":"none"},
                "inbounds":[{"listen":"127.0.0.1","port":port,"protocol":"socks","settings":{"auth":"noauth","udp":true,"ip":"127.0.0.1"}}],
                "outbounds":[self.outbound]}),
            Core::Mihomo => json!({"socks-port":port,"bind-address":"127.0.0.1","allow-lan":false,
                "mode":"rule","log-level":"silent","ipv6":true,"proxies":[self.outbound],"rules":["MATCH,selected"]}),
        }
    }
}

pub(super) struct Running {
    pub info: super::Active,
    child: Child,
    _job: OwnedHandle,
}
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) fn ready(port: u16) -> bool {
    let timeout = Duration::from_millis(300);
    let Ok(mut stream) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), timeout) else {
        return false;
    };
    let mut response = [0; 2];
    stream.set_read_timeout(Some(timeout)).is_ok()
        && stream.write_all(&[5, 1, 0]).is_ok()
        && stream.read_exact(&mut response).is_ok()
        && response == [5, 0]
}

impl Running {
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    pub fn launch(data: &Path, node: &Node, info: super::Active) -> Result<Self> {
        let port = info.port;
        if port < 1024 {
            return Err("Выберите порт от 1024 до 65535".into());
        }
        let mut cmd = node.core.command(data)?;
        let reservation = TcpListener::bind(("127.0.0.1", port))
            .map_err(|_| format!("Порт {port} занят или недоступен"))?;
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Не удалось запустить ядро — {e}"))?;
        let job = engine::bind(&child).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            format!("Не удалось привязать процесс — {e}")
        })?;
        let mut running = Self {
            info,
            child,
            _job: job,
        };
        let stdin = running
            .child
            .stdin
            .take()
            .ok_or("Нет канала конфигурации")?;
        drop(reservation);
        serde_json::to_writer(stdin, &node.config(port))
            .map_err(|_| "Ядро не приняло настройки")?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if !running.alive() {
                return Err(format!(
                    "{:?} отклонил конфигурацию. Проверьте параметры сервера и транспорта.",
                    node.core
                ));
            }
            if ready(port) && running.alive() {
                return Ok(running);
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("Ядро не открыло локальный SOCKS5 за 5 секунд".into())
    }
}
