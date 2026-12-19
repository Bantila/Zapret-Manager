use super::{Source, Usage, import};
use crate::{Result, now};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    time::Instant,
};
use url::Url;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const MAX: usize = 4 * 1024 * 1024;
fn curl() -> Result<Command> {
    let file = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Нет SystemRoot")?)
        .join(r"System32\curl.exe");
    let mut cmd = Command::new(file);
    cmd.creation_flags(CREATE_NO_WINDOW)
        .args([
            "-q",
            "--silent",
            "--fail",
            "--globoff",
            "--connect-timeout",
            "6",
        ])
        .stderr(Stdio::null());
    Ok(cmd)
}

pub(super) fn check(port: u16) -> Result<u128> {
    let start = Instant::now();
    let output = curl()?
        .args([
            "--proxy",
            &format!("socks5h://127.0.0.1:{port}"),
            "--noproxy",
            "",
            "--max-time",
            "12",
            "--output",
            "NUL",
            "--write-out",
            "%{response_code}",
            "https://www.gstatic.com/generate_204",
        ])
        .output()
        .map_err(|_| "Не удалось запустить curl.exe")?;
    if !output.status.success() || output.stdout != b"204" {
        return Err(format!(
            "Через прокси нет ответа HTTP 204 от www.gstatic.com (curl {})",
            output.status.code().unwrap_or(-1)
        ));
    }
    Ok(start.elapsed().as_millis())
}

fn fetch(url: &Url) -> Result<String> {
    let loopback = url.scheme() == "http"
        && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if !(loopback || url.scheme() == "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Для подписки нужен HTTPS без логина в адресе. HTTP разрешён только на этом компьютере.".into());
    }
    let mut child = curl()?
        .args([
            "--proto",
            if loopback { "=http" } else { "=https" },
            "--proto-redir",
            "=https",
            "--location",
            "--max-redirs",
            "4",
            "--max-time",
            "18",
            "--max-filesize",
            &MAX.to_string(),
            "--noproxy",
            "*",
            "--compressed",
            "--include",
            "--user-agent",
            "ZapretManager/0.4.0",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "Не удалось запустить curl.exe")?;
    let result = (|| -> Result<String> {
        // Keep the subscription token out of the system process list.
        let address = url.as_str().replace('\\', "\\\\").replace('"', "\\\"");
        writeln!(child.stdin.take().unwrap(), "url = \"{address}\"")
            .map_err(|_| "Ошибка передачи адреса")?;
        let limit = MAX + 128 * 1024;
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .unwrap()
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Ошибка загрузки")?;
        if bytes.len() > limit {
            return Err("Подписка больше 4 МиБ".into());
        }
        let status = child.wait().map_err(|_| "Ошибка ожидания curl.exe")?;
        if !status.success() {
            return Err(format!(
                "Не удалось получить подписку (curl {})",
                status.code().unwrap_or(-1)
            ));
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
fn response(mut raw: &str) -> Result<(&str, &str)> {
    loop {
        let (headers, body) = raw
            .split_once("\r\n\r\n")
            .or_else(|| raw.split_once("\n\n"))
            .ok_or("Нет заголовков HTTP")?;
        let status = headers
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .ok_or("Нет статуса HTTP")?;
        if status == "200" {
            return Ok((headers, body));
        }
        if !(status.starts_with('3') || status.starts_with('1')) {
            return Err("Сервер не вернул подписку".into());
        }
        raw = body
    }
}
fn metadata(headers: &str) -> (String, Usage) {
    let mut usage = Usage::default();
    let mut title = String::new();
    for line in headers.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.to_ascii_lowercase().as_str() {
            "profile-title" => {
                title = import::label(
                    &value
                        .strip_prefix("base64:")
                        .and_then(import::b64)
                        .unwrap_or_else(|| value.to_owned()),
                )
            }
            "subscription-userinfo" => {
                for field in value.split(';') {
                    let Some((name, n)) = field.split_once('=') else {
                        continue;
                    };
                    let Ok(n) = n.trim().parse::<u64>() else {
                        continue;
                    };
                    match name.trim().to_ascii_lowercase().as_str() {
                        "upload" | "download" => {
                            usage.used = Some(usage.used.unwrap_or(0).saturating_add(n))
                        }
                        "total" if n > 0 => usage.total = Some(n),
                        "expire" if n > 0 && n < 253402300800 => usage.expire = Some(n),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    (title, usage)
}
impl Source {
    pub fn create(id: u32, name: &str, text: &str) -> Result<Self> {
        let text = text.trim();
        if text.is_empty() || text.len() > MAX {
            return Err("Вставьте ссылку или список размером до 4 МиБ".into());
        }
        let mut name = import::label(name);
        let mut address = None;
        let mut usage = Usage::default();
        let data;
        let body = if !text.contains(['\n', '\r'])
            && (text.starts_with("https://") || text.starts_with("http://"))
        {
            if text.len() > 8192 {
                return Err("Слишком длинная ссылка".into());
            }
            let url = Url::parse(text).map_err(|_| "Проверьте URL подписки")?;
            data = fetch(&url)?;
            let (headers, body) = response(&data)?;
            let (title, stats) = metadata(headers);
            usage = stats;
            if name.is_empty() {
                name = if title.is_empty() {
                    url.host_str().unwrap_or("Подписка").to_owned()
                } else {
                    title
                }
            }
            address = Some(text.to_owned());
            body
        } else {
            text
        };
        let (nodes, skipped) = import::parse(body)?;
        if name.is_empty() {
            name = if nodes.len() == 1 {
                nodes[0].name.clone()
            } else {
                format!("Список {id}")
            }
        }
        Ok(Self {
            id,
            name,
            address,
            nodes,
            skipped,
            usage,
            updated: now(),
            attempt: now(),
            error: None,
            auto: false,
        })
    }
    pub fn refresh(&mut self) -> Result<()> {
        let url = self
            .address
            .as_deref()
            .ok_or("У этого списка нет подписки")?;
        match Self::create(self.id, &self.name, url) {
            Ok(mut new) => {
                new.auto = self.auto;
                new.reconcile(self);
                *self = new
            }
            Err(error) => {
                self.attempt = now();
                self.error = Some(error)
            }
        }
        Ok(())
    }
}
