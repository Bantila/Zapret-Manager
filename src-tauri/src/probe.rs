use serde::Serialize;
use std::{os::windows::process::CommandExt, process::Command, thread};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

// GET the actual page and media assets. Redirects, block pages of the wrong type
// and empty responses are not counted as successful downloads.
const TARGETS: [(&str, &str); 4] = [
    ("https://www.youtube.com/", "text/html"),
    ("https://discord.com/api/v10/gateway", "application/json"),
    (
        "https://i.ytimg.com/vi/jNQXAC9IVRw/hqdefault.jpg",
        "image/jpeg",
    ),
    (
        "https://cdn.discordapp.com/embed/avatars/0.png",
        "image/png",
    ),
];

#[derive(Default, Serialize, Clone, Debug)]
pub struct Probe {
    pub ms: Option<u32>,
    pub detail: String,
}
fn failure(reason: &str) -> Probe {
    Probe {
        ms: None,
        detail: reason.into(),
    }
}
fn parse(line: &str, mime: &str) -> Probe {
    let mut fields = line.split_whitespace();
    let code = fields.next().unwrap_or("-");
    if code != "200" {
        return failure(&format!("HTTP {code}"));
    }
    let Some(t) = fields.next().and_then(|x| x.parse::<f64>().ok()) else {
        return failure("Нет времени ответа");
    };
    let size = fields
        .next()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or_default();
    if size == 0 || fields.next().and_then(|s| s.split(';').next()) != Some(mime) {
        return failure("Неожиданный ответ");
    }
    Probe {
        ms: Some((t * 1000.).round() as u32),
        detail: format!("HTTP 200 · {size} байт"),
    }
}
fn get((url, mime): (&str, &str)) -> Probe {
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
        .join(r"System32\curl.exe");
    let out = Command::new(curl)
        .args([
            "-q",
            "--noproxy",
            "*",
            "-sS",
            "--max-time",
            "6",
            "--output",
            "NUL",
            "--write-out",
            "%{http_code} %{time_total} %{size_download} %{content_type}",
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match out {
        Ok(res) if res.status.success() => parse(&String::from_utf8_lossy(&res.stdout), mime),
        Ok(res) => failure(match res.status.code() {
            Some(6) => "Ошибка DNS",
            Some(7) => "Нет соединения",
            Some(28) => "Тайм-аут",
            Some(35 | 60) => "Ошибка TLS",
            _ => {
                return failure(
                    &String::from_utf8_lossy(&res.stderr)
                        .trim()
                        .chars()
                        .take(170)
                        .collect::<String>(),
                );
            }
        }),
        Err(e) => failure(&format!("curl.exe — {e}")),
    }
}
pub type Batch = [Probe; 4];
pub fn run() -> Batch {
    TARGETS
        .map(|target| thread::spawn(move || get(target)))
        .map(|h| h.join().unwrap_or_else(|_| failure("Ошибка проверки")))
}

#[derive(Clone, Serialize, Debug)]
pub struct Score {
    pub id: Option<usize>,
    pub hits: [u8; 4],
    pub total: u8,
    pub avg: Option<u32>,
}
impl Score {
    pub fn from(id: Option<usize>, rounds: &[Batch; 2]) -> Self {
        let mut hits = [0; 4];
        let mut time = 0u32;
        for batch in rounds {
            for (i, p) in batch.iter().enumerate() {
                if let Some(t) = p.ms {
                    hits[i] += 1;
                    time += t;
                }
            }
        }
        let total = hits.iter().sum::<u8>();
        Self {
            id,
            hits,
            total,
            avg: time.checked_div(total as u32),
        }
    }
    fn key(&self) -> (u8, u8, std::cmp::Reverse<u32>) {
        (
            self.hits.iter().filter(|&&n| n == 2).count() as u8,
            self.total,
            std::cmp::Reverse(self.avg.unwrap_or(u32::MAX)),
        )
    }
}
// Refuse a trade-off where an endpoint that used to work gets worse.
pub fn winner(rows: &[Score]) -> Option<usize> {
    let baseline = rows.first()?;
    rows.iter()
        .filter(|r| {
            r.id.is_some()
                && r.total > baseline.total
                && r.hits.iter().zip(baseline.hits).all(|(&n, b)| n >= b)
        })
        .max_by_key(|r| r.key())
        .and_then(|r| r.id)
}
pub fn fastest_if_tied(rows: &[Score]) -> Option<usize> {
    if rows.first()?.total != 8 {
        return None;
    }
    rows.iter()
        .skip(1)
        .filter(|r| r.total == 8)
        .min_by_key(|r| r.avg.unwrap_or(u32::MAX))
        .and_then(|r| r.id)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: Option<usize>, hits: [u8; 4], ms: u32) -> Score {
        Score {
            id,
            hits,
            total: hits.iter().sum(),
            avg: Some(ms),
        }
    }
    #[test]
    fn no_regressions() {
        let base = row(None, [2, 0, 1, 1], 90);
        assert_eq!(
            winner(&[base.clone(), row(Some(1), [1, 2, 2, 2], 30)]),
            None
        );
        assert_eq!(
            winner(&[base.clone(), row(Some(2), [2, 0, 1, 1], 10)]),
            None
        );
        assert_eq!(
            winner(&[
                base,
                row(Some(3), [2, 1, 1, 1], 20),
                row(Some(4), [2, 2, 1, 1], 500),
                row(Some(5), [2, 1, 2, 1], 200)
            ]),
            Some(5)
        );
    }
    #[test]
    fn tied_profiles_do_not_trigger_activation() {
        let rows = [
            row(None, [2; 4], 480),
            row(Some(0), [2; 4], 351),
            row(Some(1), [2; 4], 391),
            row(Some(2), [1, 2, 2, 2], 200),
        ];
        assert_eq!(winner(&rows), None);
        assert_eq!(fastest_if_tied(&rows), Some(0));
    }
    #[test]
    fn ignore_bad_http() {
        assert_eq!(
            parse("200 0.054 70 text/html; charset=utf-8", "text/html").ms,
            Some(54)
        );
        for line in [
            "200 1 4 image/png",
            "403 1 4 text/html",
            "200 1 0 text/html",
            "302 1 20 text/html",
        ] {
            assert!(parse(line, "text/html").ms.is_none());
        }
    }
    #[test]
    #[ignore = "live HTTPS"]
    fn live() {
        let r = run();
        println!("{r:?}");
        assert!(r.iter().all(|p| p.ms.is_some()))
    }
}
