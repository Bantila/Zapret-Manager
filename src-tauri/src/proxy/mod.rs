mod feeds;
mod geo;
mod import;
mod router;
pub(crate) mod routes;
mod runtime;
mod subscription;
#[cfg(test)]
mod tests;
mod throne;

use crate::{Result, release};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, path::Path, sync::Mutex};
use tauri::Manager;
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
enum Core {
    Xray,
    Mihomo,
}
#[derive(Deserialize, Serialize)]
struct Node {
    #[serde(default)]
    key: String,
    core: Core,
    name: String,
    protocol: String,
    host: String,
    port: u16,
    transport: String,
    outbound: Value,
}
#[derive(Default, Deserialize, Serialize)]
struct Usage {
    used: Option<u64>,
    total: Option<u64>,
    expire: Option<u64>,
}
#[derive(Deserialize, Serialize)]
struct Source {
    id: u32,
    name: String,
    address: Option<String>,
    nodes: Vec<Node>,
    skipped: usize,
    usage: Usage,
    updated: u64,
    attempt: u64,
    error: Option<String>,
    auto: bool,
}
#[derive(Default, Deserialize, Serialize)]
struct Library {
    #[serde(default)]
    routing: Option<routes::Book>,
    last_id: u32,
    sources: Vec<Source>,
}
#[derive(Serialize)]
struct Active {
    source: u32,
    index: usize,
    name: String,
    port: u16,
    core: Core,
    updated: u64,
}

fn protect(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().map_err(|_| "Слишком большой файл")?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // DPAPI reads input synchronously and returns an allocated buffer owned by us.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err("Windows DPAPI не смогла обработать хранилище прокси".into());
        }
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}
impl Library {
    fn load(path: &Path) -> Result<Self> {
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&protect(&data, false)?)
                .map_err(|_| "Не удалось прочитать список прокси".into()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    fn save(&self, path: &Path) -> Result<()> {
        let data = serde_json::to_vec(self).map_err(|_| "Ошибка сохранения прокси")?;
        if data.len() > 24 * 1024 * 1024 {
            return Err("Хранилище прокси заполнено (24 МиБ)".into());
        }
        release::save(path, &protect(&data, true)?)
    }
    fn summary(&self) -> Value {
        // Only presentation fields cross IPC, never credentials, configs or subscription URLs.
        Value::Array(self.sources.iter().map(|s|{
            let nodes:Vec<_>=s.nodes.iter().map(|n|json!({"name":n.name,"host":n.host,"port":n.port,
                "protocol":n.protocol,"transport":n.transport,"core":n.core})).collect();
            json!({"id":s.id,"name":s.name,"remote":s.address.is_some(),"auto":s.auto,
                "updated":s.updated,"attempt":s.attempt,"error":s.error,"usage":s.usage,"skipped":s.skipped,"nodes":nodes})
        }).collect())
    }
}
#[derive(Deserialize)]
pub(crate) struct Request {
    action: String,
    #[serde(default)]
    id: u32,
    #[serde(default)]
    index: usize,
    #[serde(default)]
    updated: u64,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    name: String,
    #[serde(default)]
    input: String,
}
#[derive(Default)]
pub(crate) struct Client {
    running: Option<runtime::Running>,
    router: Option<router::Session>,
}
impl Client {
    fn run(&mut self, root: &Path, r: Request) -> Result<Value> {
        if self.running.as_mut().is_some_and(|p| !p.alive()) {
            self.running = None
        }
        match r.action.as_str() {
            "stop" => {
                self.running = None;
                return Ok(Value::Null);
            }
            "status" => return Ok(json!(self.running.as_ref().map(|p| &p.info))),
            "check" => {
                let active = self.running.as_ref().ok_or("Сначала запустите прокси")?;
                return subscription::check(active.info.port).map(|ms| json!(ms));
            }
            _ => {}
        }
        let path = root.join("proxy-v1.dat");
        // Interlock separate manager instances while modifying the encrypted snapshot.
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let guard = fs::File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(root.join("proxy.lock"))
            .map_err(|e| e.to_string())?;
        guard.try_lock().map_err(|_| "Прокси занят в другом окне")?;
        let mut db = Library::load(&path)?;
        let mut focus = r.id;
        match r.action.as_str() {
            "list" => {}
            "add" => {
                if db
                    .sources
                    .iter()
                    .any(|s| s.address.as_deref() == Some(r.input.trim()))
                {
                    return Err("Эта подписка уже добавлена".into());
                }
                db.last_id += 1;
                focus = db.last_id;
                db.sources.push(Source::create(focus, &r.name, &r.input)?);
            }
            action => {
                let pos = db
                    .sources
                    .iter()
                    .position(|s| s.id == r.id)
                    .ok_or("Выберите источник")?;
                let src = &mut db.sources[pos];
                if r.updated != src.updated {
                    return Err("Список уже изменился. Откройте раздел заново.".into());
                }
                match action {
                    "update" => src.refresh()?,
                    "auto" if src.address.is_some() => src.auto = !src.auto,
                    "remove" => {
                        if let Some(book) = &db.routing
                            && book.uses(src)
                        {
                            return Err("Источник используется в роутинге. Сначала измените связанные правила.".into());
                        }
                        if self.running.as_ref().is_some_and(|p| p.info.source == r.id) {
                            return Err("Сначала остановите прокси этого источника".into());
                        }
                        db.sources.remove(pos);
                    }
                    "start" => {
                        if self.router.is_some() {
                            return Err("Сначала остановите роутинг".into());
                        }
                        if self.running.is_some() {
                            return Err("Сначала остановите работающий прокси".into());
                        }
                        let node = src.nodes.get(r.index).ok_or("Сервер не найден")?;
                        let info = Active {
                            source: r.id,
                            index: r.index,
                            name: node.name.clone(),
                            port: r.port,
                            core: node.core,
                            updated: src.updated,
                        };
                        self.running = Some(runtime::Running::launch(root, node, info)?);
                        return Ok(json!(&self.running.as_ref().unwrap().info));
                    }
                    _ => return Err("Неизвестная команда прокси".into()),
                }
            }
        }
        if r.action != "list" {
            db.save(&path)?
        }
        Ok(
            json!({"sources":db.summary(),"focus":focus,"active":self.running.as_ref().map(|p|&p.info)}),
        )
    }
}
#[tauri::command]
pub(crate) async fn proxy_command(app: tauri::AppHandle, request: Request) -> Result<Value> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("proxy");
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Mutex<Client>>()
            .try_lock()
            .map_err(|_| "Дождитесь завершения операции прокси")?
            .run(&root, request)
    })
    .await
    .map_err(|_| "Ошибка фоновой операции прокси")?
}
