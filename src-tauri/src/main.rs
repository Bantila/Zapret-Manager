#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod engine;
mod filters;
mod login;
mod probe;
mod proxy;
mod release;
mod system;
use engine::Engine;
use probe::{Batch, Score};
use serde::Serialize;
use std::{
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{Manager, State};

type Result<T> = std::result::Result<T, String>;
type Shared = Arc<Mutex<Session>>;
#[derive(Default)]
struct Session {
    view: View,
    child: Option<Engine>,
    cancel: bool,
}
#[derive(Clone, Default, Serialize)]
struct View {
    names: Vec<&'static str>,
    admin: bool,
    version: String,
    filters: filters::Filters,
    fakes: Vec<String>,
    originals: [String; 2],
    list_info: String,
    open_tools: bool,
    open_routes: bool,
    routing: bool,
    pending: bool,
    update: String,
    autorun: bool,
    login: bool,
    external: bool,
    managed: bool,
    active: Option<usize>,
    pid: Option<u32>,
    task: String,
    phase: String,
    done: usize,
    total: usize,
    cancelling: bool,
    probes: Option<Batch>,
    measured: u64,
    rows: Vec<Score>,
    winner: Option<usize>,
    fastest: Option<usize>,
    summary: String,
    logs: Vec<(u64, String)>,
    notice: String,
    error: bool,
    serial: u32,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn lock(s: &Shared) -> MutexGuard<'_, Session> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}
impl Session {
    fn log(&mut self, line: String) {
        if self.view.logs.len() >= 160 {
            self.view.logs.remove(0);
        }
        self.view.logs.push((now(), line));
    }
    fn notify(&mut self, msg: String, bad: bool) {
        self.log(msg.clone());
        self.view.notice = msg;
        self.view.error = bad;
        self.view.serial += 1;
    }
    fn reset_probes(&mut self) {
        self.view.probes = None;
        self.view.measured = 0
    }
    fn update(&mut self) -> Result<()> {
        if self.view.task.is_empty() {
            if let Some(engine) = self.child.as_mut()
                && let Err(e) = engine.check()
            {
                self.child = None;
                self.reset_probes();
                self.notify(e, true);
            }
            self.view.active = self.child.as_ref().map(|x| x.id);
            self.view.pid = self.child.as_ref().map(|x| x.pid());
            if self.child.is_none() {
                self.view.pending = false
            }
            self.view.external = engine::conflict(self.view.pid)?;
            self.view.managed = self.view.external && system::running();
        }
        Ok(())
    }
}
#[tauri::command]
fn snapshot(state: State<Shared>) -> Result<View> {
    let mut s = lock(&state);
    s.update()?;
    Ok(s.view.clone())
}
#[tauri::command]
fn cancel(state: State<Shared>) {
    let mut s = lock(&state);
    if s.view.task == "auto" {
        s.cancel = true;
        s.view.cancelling = true
    }
}
fn check_cancel(s: &Shared) -> Result<()> {
    if lock(s).cancel {
        Err("Подбор отменён.".into())
    } else {
        Ok(())
    }
}
fn candidates(id: usize, full: bool) -> Vec<usize> {
    let ids: Vec<usize> = if full {
        (0..engine::names().len()).collect()
    } else {
        {
            let names = engine::names();
            [
                "General",
                "ALT",
                "ALT3",
                "SIMPLE FAKE",
                "FAKE TLS AUTO",
                "EXP",
            ]
            .iter()
            .filter_map(|n| names.iter().position(|v| v == n))
            .chain(0..names.len())
            .collect()
        }
    };
    let mut chosen = vec![id];
    for i in ids {
        if !chosen.contains(&i) && (full || chosen.len() < 6) {
            chosen.push(i)
        }
    }
    chosen
}
fn scan(s: &Shared, bin: &filters::Runtime, id: usize, full: bool) -> Result<Option<usize>> {
    let mut rows = Vec::new();
    let ids = candidates(id, full);
    {
        let mut data = lock(s);
        data.view.total = (ids.len() + 1) * 2;
        data.view.rows.clear();
        data.view.winner = None;
        data.view.fastest = None;
    }
    for test in std::iter::once(None).chain(ids.into_iter().map(Some)) {
        check_cancel(s)?;
        let label = test.map(|i| engine::names()[i]).unwrap_or("Без Zapret");
        lock(s).view.phase = label.into();
        let mut engine = test.map(|i| Engine::launch(bin, i)).transpose()?;
        let mut rounds = [Batch::default(), Batch::default()];
        for batch in &mut rounds {
            check_cancel(s)?;
            *batch = probe::run();
            check_cancel(s)?;
            if let Some(e) = &mut engine {
                e.check()?
            }
            if engine::conflict(engine.as_ref().map(Engine::pid))? {
                return Err("Обнаружен сторонний Zapret. Замер прерван.".into());
            }
            lock(s).view.done += 1;
        }
        let row = Score::from(test, &rounds);
        let mut data = lock(s);
        if test.is_none() {
            data.view.probes = Some(rounds[1].clone());
            data.view.measured = now();
        }
        data.log(format!("{label} — {}/8 успешных запросов", row.total));
        rows.push(row.clone());
        data.view.rows.push(row);
    }
    let winner = probe::winner(&rows);
    if winner.is_some() {
        lock(s).reset_probes();
    }
    Ok(winner)
}
fn measure(s: &Shared) -> String {
    let probes = probe::run();
    let count = probes.iter().filter(|x| x.ms.is_some()).count();
    let mut data = lock(s);
    data.view.probes = Some(probes);
    data.view.measured = now();
    format!("Доступно {count} из 4 адресов")
}
fn work(s: &Shared, action: &str, id: usize, full: bool) -> Result<String> {
    if action == "probe" {
        return Ok(measure(s));
    }
    if action == "stop" {
        let child = lock(s).child.take();
        drop(child);
        return Ok("Zapret остановлен".into());
    }
    let settings = lock(s).view.filters.clone();
    let bin = filters::prepare(&settings)?;
    let old = lock(s).child.take();
    let previous = old.as_ref().map(|c| (c.id, c.runtime.clone()));
    drop(old);
    let automatic = action == "auto";
    let attempt = (|| -> Result<Option<Engine>> {
        let target = if automatic {
            scan(s, &bin, id, full)?
        } else {
            Some(id)
        };
        check_cancel(s)?;
        if let Some(target) = target {
            lock(s).view.phase = "Запуск стратегии".into();
            let e = Engine::launch(&bin, target)?;
            check_cancel(s)?;
            Ok(Some(e))
        } else {
            Ok(None)
        }
    })();
    match attempt {
        Ok(Some(e)) => {
            let selected = e.id;
            let name = engine::names()[selected];
            {
                let mut data = lock(s);
                data.child = Some(e);
                data.view.pending = false;
                if automatic {
                    data.view.winner = Some(selected)
                }
                data.view.task = "start".into();
                data.view.phase = "Проверка доступности".into();
            }
            let result = measure(s);
            Ok(format!("Запущена {name}. {result}"))
        }
        outcome => {
            let reason = outcome.err();
            let message = reason
                .clone()
                .unwrap_or_else(|| "Стратегии не улучшили доступность.".into());
            if let Some((prior, ref original)) = previous {
                lock(s).reset_probes();
                let e = Engine::launch(original, prior).map_err(|why| {
                    format!(
                        "{message} Не удалось восстановить {}. {why}",
                        engine::names()[prior]
                    )
                })?;
                lock(s).child = Some(e);
            }
            if reason.is_some() && !lock(s).cancel {
                return Err(message);
            }
            if reason.is_none() {
                let mut data = lock(s);
                data.view.fastest = probe::fastest_if_tied(&data.view.rows);
                data.view.summary = if let Some(id) = data.view.fastest {
                    let ms = data
                        .view
                        .rows
                        .iter()
                        .find(|r| r.id == Some(id))
                        .and_then(|r| r.avg)
                        .unwrap_or_default();
                    format!(
                        "Все адреса доступны без Zapret. Среди профилей с 8 из 8 успешных запросов быстрее всего ответил {} — в среднем {ms} мс.",
                        engine::names()[id]
                    )
                } else {
                    message.clone()
                };
            }
            Ok(format!(
                "{message} {}",
                if previous.is_some() {
                    "Прежняя стратегия восстановлена."
                } else {
                    "Zapret выключен."
                }
            ))
        }
    }
}
fn begin(shared: Shared, action: String, id: usize, full: bool) -> Result<()> {
    if id >= engine::names().len()
        || !matches!(action.as_str(), "start" | "stop" | "auto" | "probe")
    {
        return Err("Неверная команда".into());
    }
    {
        let mut s = lock(&shared);
        if s.view.routing && action != "probe" {
            return Err("Сначала остановите роутинг".into());
        }
        if !s.view.task.is_empty() {
            return Err("Дождитесь завершения операции".into());
        }
        s.update()?;
        if matches!(action.as_str(), "start" | "auto") && s.view.external {
            return Err("Остановите другой Zapret перед запуском.".into());
        }
        if action == "stop" && s.child.is_none() {
            return Err("Нет запущенной стратегии".into());
        }
        s.view.task = action.clone();
        s.view.summary.clear();
        s.view.done = 0;
        s.view.total = 0;
        s.cancel = false;
        s.view.cancelling = false;
        if action != "probe" {
            s.reset_probes();
            s.view.active = None;
            s.view.pid = None;
        }
        let label = match action.as_str() {
            "auto" => "Автоподбор",
            "probe" => "Проверка доступности",
            "stop" => "Остановка",
            _ => "Запуск",
        };
        s.view.phase = label.into();
        s.log(label.into());
    }
    thread::spawn(move || {
        let result = work(&shared, &action, id, full);
        let mut s = lock(&shared);
        s.view.task.clear();
        s.view.phase.clear();
        s.view.cancelling = false;
        match result {
            Ok(msg) => s.notify(msg, false),
            Err(e) => s.notify(e, true),
        }
    });
    Ok(())
}
#[tauri::command]
fn execute(
    app: tauri::AppHandle,
    state: State<Shared>,
    action: String,
    id: usize,
    full: bool,
) -> Result<()> {
    if !lock(&state).view.task.is_empty() {
        return Err("Дождитесь завершения операции".into());
    }
    if matches!(action.as_str(), "auto" | "start" | "tools" | "routes") && !engine::admin() {
        if id >= engine::names().len() {
            return Err("Неизвестный профиль".into());
        }
        engine::elevate(&action, id, full)?;
        app.exit(0);
        return Ok(());
    }
    begin(state.inner().clone(), action, id, full)
}
#[tauri::command]
fn autorun(state: State<Shared>, enabled: bool) -> Result<bool> {
    login::set(enabled).map_err(|e| e.to_string())?;
    let actual = login::enabled();
    lock(&state).view.autorun = actual;
    Ok(actual)
}
#[tauri::command]
fn focus_editor(webview: tauri::Webview) -> Result<()> {
    webview.set_focus().map_err(|e| e.to_string())
}
fn main() {
    let mut session = Session::default();
    session.view.admin = engine::admin();
    session.view.filters = filters::Filters::load();
    session.view.open_tools =
        session.view.admin && std::env::args().nth(2).as_deref() == Some("tools");
    session.view.open_routes =
        session.view.admin && std::env::args().nth(2).as_deref() == Some("routes");
    session.view.autorun = login::enabled();
    session.view.login = std::env::args().nth(1).as_deref() == Some("--login");
    session.view.task = "update".into();
    session.view.update = "Проверка обновлений…".into();
    session.view.version = release::BASE.into();
    session.log("Менеджер запущен".into());
    let state = Arc::new(Mutex::new(session));
    tauri::Builder::default()
        .manage(state)
        .manage(Mutex::new(proxy::Client::default()))
        .setup(|app| {
            let cache = app.path().app_local_data_dir()?.join("releases");
            let s = app.state::<Shared>().inner().clone();
            thread::spawn(move || {
                let automatic=lock(&s).view.filters.updates;
                let update = release::initialize(&cache,automatic);
                let b=release::current();
                let info=system::list_info(b);
                {
                    let mut data = lock(&s);
                    data.view.names = engine::names();
                    data.view.fakes=filters::fakes(b);
                    data.view.originals=filters::defaults(b);
                    data.view.list_info=info;
                    if data.view.filters.validate(b).is_err(){
                        data.view.filters=filters::Filters{updates:automatic,..Default::default()};
                        data.notify("Некоторые сохранённые фильтры несовместимы со сборкой. Загружены стандартные параметры.".into(),true);
                    }
                    data.view.version = release::current().tag.clone();
                    data.view.update = update;
                    data.view.task.clear();
                    let msg = format!("Flowseal {} · {}", data.view.version, data.view.update);
                    data.log(msg);
                }
                let args: Vec<_> = std::env::args().skip(1).collect();
                if let [flag, action, id, full, tag] = args.as_slice()
                    && flag == "--resume"
                    && engine::admin()
                    && matches!(action.as_str(), "auto" | "start")
                    && let Ok(id) = id.parse()
                {
                    if tag != &release::current().tag {
                        lock(&s).notify(
                            "Версия Flowseal изменилась. Выберите профиль повторно.".into(),
                            true,
                        );
                    } else if let Err(e) = begin(s.clone(), action.clone(), id, full == "true") {
                        lock(&s).notify(e, true);
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![snapshot, execute, cancel, autorun, focus_editor, system::configure, system::tool, proxy::proxy_command, proxy::routes::route_command])
        .run(tauri::generate_context!())
        .expect("Запуск Tauri");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires administrator privileges and temporarily filters live traffic"]
    fn live_quick_scan() {
        use std::{io::Write, time::Duration};
        assert!(engine::admin());
        assert!(!engine::conflict(None).unwrap());
        engine::prepare().unwrap();
        let report_path = release::root().unwrap().join("quick-test.log");
        let mut report = std::fs::File::create(report_path).unwrap();
        let shared = Shared::default();
        let mut lines = 0;
        begin(shared.clone(), "auto".into(), 0, false).unwrap();
        loop {
            thread::sleep(Duration::from_millis(150));
            let view = lock(&shared).view.clone();
            for (time, line) in view.logs.iter().skip(lines) {
                writeln!(report, "{time} {line}").unwrap();
            }
            lines = view.logs.len();
            if view.task.is_empty() {
                drop(lock(&shared).child.take());
                for row in &view.rows {
                    writeln!(
                        report,
                        "{} {:?} {:?} ms",
                        row.id.map(|id| engine::names()[id]).unwrap_or("Baseline"),
                        row.hits,
                        row.avg
                    )
                    .unwrap();
                }
                let clean = !engine::conflict(None).unwrap();
                writeln!(report, "No winws/winws2 left = {clean}").unwrap();
                assert!(clean && !view.error && view.done == 14 && view.rows.len() == 7);
                break;
            }
        }
    }
    #[test]
    fn quick_and_full() {
        for n in 0..24 {
            for full in [true, false] {
                let mut a = candidates(n, full);
                assert_eq!(a[0], n);
                a.sort();
                a.dedup();
                assert_eq!(a.len(), if full { 24 } else { 6 });
            }
        }
    }
    #[test]
    fn reject_invalid_actions() {
        let state = Shared::default();
        for (cmd, id) in [("start", 24), ("stop", 0), ("custom", 1)] {
            assert!(begin(state.clone(), cmd.into(), id, true).is_err())
        }
        lock(&state).view.task = "auto".into();
        assert!(begin(state, "probe".into(), 0, false).is_err());
    }
}
