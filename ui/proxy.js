"use strict";
(() => {
  const el = (name) => $("#px-" + name);
  const call = (request) => invoke("proxy_command", { request });
  const selectedSource = () => sources.find((s) => s.id === focus);
  const date = (seconds) => new Date(seconds * 1000).toLocaleString("ru-RU", {
    day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit"
  });
  const bytes = (n) => {
    const k = Math.min(4, Math.floor(Math.log(Math.max(1, n)) / Math.log(1024)));
    return (n / 1024 ** k).toLocaleString("ru-RU", {maximumFractionDigits: 2}) +
      " " + ["Б","КиБ","МиБ","ГиБ","ТиБ"][k];
  };
  const make = (tag, text, cls) => {
    const item = document.createElement(tag);
    if (text) item.textContent = text;
    if (cls) item.className = cls;
    return item;
  };
  let sources = [], focus = Number(localStorage.proxySource), active = null;
  let busy = false, polling = false, visible = 60;
  el("port").value = localStorage.proxyPort || "10808";
  function message(text, error = false) {
    el("message").textContent = text;
    el("message").classList.toggle("bad", error);
    el("message").hidden = !text;
  }
  function showForm(show) {
    el("form").hidden = !show;
    el("close").hidden = !sources.length;
    if (!show) el("form").reset();
  }
  function chooseSource(id) {
    focus = id;
    localStorage.proxySource = String(id);
    visible = 60;
    el("search").value = "";
  }
  function drawNodes() {
    const src = selectedSource();
    if (!src) return;
    const search = el("search").value.trim().toLowerCase();
    const rows = [];
    let matches = 0;
    src.nodes.forEach((n, index) => {
      const host = (n.host.includes(":") ? "[" + n.host + "]" : n.host) + ":" + n.port;
      if (![n.name, n.protocol, host, n.transport, n.core].join(" ").toLowerCase().includes(search)) return;
      if (++matches > visible) return;
      const current = active?.source === src.id && active.index === index && active.updated === src.updated;
      const row = make("div", "", "px-node" + (current ? " current" : ""));
      const details = make("div");
      details.append(make("strong", n.name), make("small", host + " · " + n.core));
      const protocol = make("div", n.protocol, "px-protocol");
      const transport = make("small", n.transport);
      if (n.transport.includes("без проверки")) transport.className = "px-warn";
      protocol.append(transport);
      const button = make("button", current ? "Запущен" : "Запустить", current ? "link" : "btn plain");
      button.disabled = !!active;
      if (active && !current) button.title = "Остановите работающий прокси перед сменой сервера";
      button.onclick = () => {
        if (!el("port").reportValidity() || !el("port").value) return;
        const port = el("port").valueAsNumber;
        const start = () => run("start", { index, port, id: src.id, updated: src.updated });
        if (n.transport.includes("без проверки"))
          modal("Отключена проверка TLS", ["В настройках сервера отключена проверка сертификата. Подлинность сервера может быть не подтверждена."], "Запустить", start);
        else start();
      };
      row.append(details, protocol, button);
      rows.push(row);
    });
    if (matches > visible) {
      const more = make("button", "Показать ещё · осталось " + (matches - visible), "link px-more");
      more.onclick = () => { visible += 60; drawNodes(); };
      rows.push(more);
    }
    if (!matches) rows.push(make("p","Нет совпадений","px-more"));
    el("nodes").replaceChildren(...rows);
  }
  function renderProxy() {
    const src = selectedSource();
    const running = !!active;
    const old = active && sources.find((s) => s.id === active.source)?.updated !== active.updated;
    $('nav [data-page="proxy"]').classList.toggle("running", running);
    $(".px-status").classList.toggle("running", running);
    el("state").textContent = running ? "SOCKS5 запущен · " + active.name : "Локальный прокси выключен";
    el("desc").textContent = running ? active.core + (old ? " · Список изменился. Для применения перезапустите прокси." :
      " · Для проверки сервера нажмите «Проверить».") : "Укажите этот SOCKS5 в приложении, которое должно работать через прокси.";
    el("port").disabled = running;
    if (running) el("port").value = active.port;
    el("stop").hidden = el("check").hidden = !running;
    $(".px-layout").hidden = !src;
    if (!src) return;
    el("list").replaceChildren(...sources.map((s) => {
      const b = make("button", "", s === src ? "selected" : "");
      b.append(make("strong", s.name), make("small", (s.remote ? "Подписка" : "Локально") + " · " + s.nodes.length +
        (s.error ? " · Ошибка" : s.usage.expire && s.usage.expire * 1000 < Date.now() ? " · Истекла" : "")));
      b.onclick = () => { chooseSource(s.id); renderProxy(); message(""); };
      return b;
    }));
    el("title").textContent = src.name;
    el("meta").textContent = "Серверов " + src.nodes.length + (src.skipped ? " · Пропущено " + src.skipped : "") +
      (src.remote ? " · Обновлено " : " · Добавлено ") + date(src.updated);
    el("refresh").hidden = el("auto-row").hidden = !src.remote;
    el("auto").checked = src.auto;
    el("error").hidden = !src.error;
    el("error").textContent = src.error ? date(src.attempt) + " · " + src.error + " Оставлен предыдущий список." : "";
    const {used, total, expire} = src.usage;
    el("usage").hidden = used == null && !total && !expire;
    el("traffic").textContent = (used != null ? "Использовано " + bytes(used) : "") +
      (total ? (used != null ? " из " : "Лимит ") + bytes(total) : "");
    const expired = expire * 1000 < Date.now();
    el("expire").textContent = expire ? (expired ? "Истекла " : "До ") + date(expire) : "";
    el("expire").classList.toggle("px-warn", !!expire && expired);
    el("quota").hidden = !total || used == null;
    if (total) el("quota").value = used / total;
    drawNodes();
  }
  async function run(action, extra = {}, background = false) {
    if (busy || !invoke) return;
    busy = true;
    const current = selectedSource();
    const request = {action, id: focus || 0, updated: current?.updated || 0, ...extra};
    const progress = {start:"Запуск ядра…", update:"Обновление подписки…", add:"Импорт…", check:"Проверка HTTPS через прокси…"};
    const submit = el("form").querySelector('[type="submit"]');
    submit.disabled = true;
    if (action === "add") el("input").readOnly = el("name").readOnly = true;
    if (progress[action]) message(progress[action]);
    try {
      const result = await call(request);
      if (action === "start" || action === "stop") {
        active = result;
        if (active) localStorage.proxyPort = String(active.port);
        message("");
      } else if (action === "check") {
        message("www.gstatic.com · HTTP 204 через прокси за " + result + " мс");
      } else {
        sources = result.sources;
        active = result.active;
        if (action === "add" || !selectedSource()) chooseSource(action === "add" ? result.focus : sources[0]?.id || 0);
        if (!sources.length || action === "add") showForm(!sources.length);
        el("close").hidden = !sources.length;
        if (action !== "list") message("");
        if (action === "update" && !sources.find(s => s.id === request.id)?.error && !background)
          toast("Подписка обновлена");
      }
      renderProxy();
    } catch (e) {
      message(String(e), true);
      if (page !== "proxy" && !background) toast(String(e));
      if (action === "auto") el("auto").checked = current.auto;
    } finally {
      el("input").readOnly = el("name").readOnly = false;
      submit.disabled = false;
      busy = false;
    }
  }
  el("search").oninput = () => { visible = 60; drawNodes(); };
  el("port").required = true;
  el("copy").onclick = async () => {
    if (!el("port").reportValidity()) return;
    try {
      await navigator.clipboard.writeText("127.0.0.1:" + el("port").valueAsNumber);
      toast("Адрес SOCKS5 скопирован");
    } catch { toast("Не удалось скопировать адрес"); }
  };
  el("form").onsubmit = (event) => {
    event.preventDefault();
    run("add", {name: el("name").value, input: el("input").value});
  };
  el("close").onclick = () => showForm(false);
  async function pasteInto(field) {
    if(field.readOnly)return;
    try {
      const raw=await navigator.clipboard.readText();
      const text=field===el("name")?raw.replace(/[\r\n]+/g," ").trim():raw;
      if(!text)throw Error();
      if(text.length + field.value.length - (field.selectionEnd-field.selectionStart)>field.maxLength)
        return message("Слишком большой текст",true);
      field.setRangeText(text,field.selectionStart,field.selectionEnd,"end");
      field.dispatchEvent(new Event("input",{bubbles:true}));
      message("");
      field.focus();
    }catch{field.focus();message("Буфер недоступен или пуст. Используйте Ctrl+V.",true)}
  }
  el("paste").onclick=()=>pasteInto(el("input"));
  el("paste-name").onclick=()=>pasteInto(el("name"));
  el("add").onclick = () => { showForm(true); el("input").focus(); };
  el("refresh").onclick = () => run("update");
  el("auto").onchange = () => run("auto");
  el("check").onclick = () => run("check");
  el("stop").onclick = () => run("stop");
  el("remove").onclick = () => {
    const src = selectedSource();
    modal("Удалить источник?", ["«" + src.name + "» и его серверы будут удалены из менеджера."],
      "Удалить", () => run("remove", {id: src.id, updated: src.updated}));
  };
  window.openProxy = () => run("list");
  async function schedule() {
    if (busy) return;
    const due = sources.find(s => s.auto && Date.now() / 1000 - s.attempt >= 21600);
    if (due) await run("update", {id: due.id, updated: due.updated}, true);
  }
  if (invoke) {
    run("list").then(schedule);
    setInterval(schedule, 60000);
    setInterval(async () => {
      if (!active || busy || polling) return;
      polling = true;
      const previous = active;
      try {
        if (!(await call({action:"status"})) && !busy && previous === active) {
          active = null;
          renderProxy();
          message("Процесс прокси завершился.", true);
          toast("Процесс прокси завершился");
        }
      } catch (e) { if (!busy) message(String(e), true); }
      finally { polling = false; }
    }, 2000);
  }
})();
