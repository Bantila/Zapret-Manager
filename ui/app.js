"use strict";
const $ = (s) => document.querySelector(s);
const all = (s) => Array.from(document.querySelectorAll(s));
document.documentElement.classList.toggle(
  "light",
  localStorage.theme === "light",
);
const paths = {
  game: "M8 5h8q4 0 5 5l1 6c.6 4-2 5-4 3l-3-3H9l-3 3c-2 2-4.6 1-4-3l1-6Q4 5 8 5ZM6 10.5h5M8.5 8v5M15.5 11h.15M18 9h.15",
  sun: "M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0M12 2v2m0 16v2M2 12h2m16 0h2M4.9 4.9l1.5 1.5m11.2 11.2 1.5 1.5m0-14.2-1.5 1.5M6.4 17.6l-1.5 1.5",
  moon: "M21 13A9 9 0 1 1 11 3a7.5 7.5 0 0 0 10 10Z",
  right: "m9 6 6 6-6 6",
  tune: "M3 7h3m5 0h10M3 17h10m5 0h3M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0",
  pulse: "M2 12h5l3-9 4 18 3-9h5",

  grid: "M4 3h5q1 0 1 1v5q0 1-1 1H4q-1 0-1-1V4q0-1 1-1Zm11 0h5q1 0 1 1v5q0 1-1 1h-5q-1 0-1-1V4q0-1 1-1ZM4 14h5q1 0 1 1v5q0 1-1 1H4q-1 0-1-1v-5q0-1 1-1Zm11 0h5q1 0 1 1v5q0 1-1 1h-5q-1 0-1-1v-5q0-1 1-1Z",
  layers: "m12 2 10 5-10 5L2 7zM2 12l10 5 10-5M2 17l10 5 10-5",
  journal:
    "M5 3h14a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V4q0-1 1-1M8 8h8M8 12h8M8 16h5",
  settings:
    "m9 4 1-2h4l1 2 2 1 2-.2 2.2 3.6-1.4 2v3.2l1.4 2-2.2 3.6-2-.2-2 1-1 2h-4l-1-2-2-1-2 .2-2.2-3.6 1.4-2v-3.2l-1.4-2L5 4.8 7 5ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0",
  help: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M9 9a3 3 0 1 1 4.4 2.65Q12 12.5 12 14m0 3h.01",
  box: "M12 2 3 7v10l9 5 9-5V7L12 2ZM3 7l9 5 9-5M12 12v10M7.5 4.5l9 5",
  shield: "M12 2c3 2 6 3 8 3v6q0 7-8 11Q4 18 4 11V5q4 0 8-3ZM9 12l2 2 4-4",
  down: "m6 9 6 6 6-6",
  power: "M12 2v10M6.5 5.7a9 9 0 1 0 11 0",
  magic:
    "m3 17 11-11 4 4L6 22l-4-4zM11 9l4 4M5 2v5M2.5 4.5h5M19 1v5M16.5 3.5h5M19 15v6M16 18h6",
  arrow: "M4 12h16m-6-6 6 6-6 6",
  refresh:
    "M20 5v5h-5M4 19v-5h5M4 9a8.5 8.5 0 0 1 16 1M4 14a8.5 8.5 0 0 0 16 1",
  close: "m6 6 12 12M6 18 18 6",
  copy: "M9 8h10q2 0 2 2v9q0 2-2 2H9q-2 0-2-2v-9q0-2 2-2ZM16 5V4q0-2-2-2H5q-2 0-2 2v10q0 2 2 2",
  search: "M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0M16 16l5 5",
};
for (const i of all("[data-icon]"))
  i.innerHTML =
    '<svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="' +
    paths[i.dataset.icon] +
    '"/></svg>';

const services = [
  [
    "YouTube",
    "www.youtube.com",
    '<rect x="1" y="4.5" width="22" height="15" rx="4"/><path d="M10 8.5v7l6-3.5Z" fill="white"/>',
  ],
  [
    "Discord",
    "discord.com",
    '<path d="M5 5Q8 3 10 3l.6 1.6h2.8L14 3q2 0 5 2 4 5 4 12-3 3-6 3l-1.4-2.1 2-1.1-.6-.5Q12 19 7 16.3l-.6.5 2 1.1L7 20q-3 0-6-3Q1 10 5 5"/><g fill="white"><ellipse cx="8.5" cy="12" rx="2" ry="2.4"/><ellipse cx="15.5" cy="12" rx="2" ry="2.4"/></g>',
  ],
  [
    "Превью YouTube",
    "i.ytimg.com",
    '<g stroke="currentColor" stroke-width="1.9" fill="none"><rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="8" cy="9" r="1.4"/><path d="m5 19 5-5 2 2 5-6 4 5"/></g>',
  ],
  [
    "Discord CDN",
    "cdn.discordapp.com",
    '<path fill="none" stroke="currentColor" stroke-width="2" d="M7 19a5.5 5.5 0 0 1-1.7-10.7 7 7 0 0 1 13.2 1.4A4.7 4.7 0 0 1 18 19Z"/>',
  ],
];
for (const [i, [name, host, logo]] of services.entries()) {
  const el = document.createElement("div");
  el.className = "service";
  el.innerHTML =
    '<div class="logo ' +
    (i % 2 ? "discord" : "youtube") +
    '"><svg aria-hidden="true" fill="currentColor" viewBox="0 0 24 24">' +
    logo +
    "</svg></div><b>" +
    name +
    '</b><span class="domain">' +
    host +
    '</span><span class="duration">—</span><span class="mark">Нет данных</span>';
  $("#targets").append(el);
}

// Draw the dial at the physical pixel density of the webview.
function draw() {
  const canvas = $("canvas"),
    w = canvas.clientWidth,
    h = canvas.clientHeight;
  if (!w || !h) return;
  const scale = Math.min(2, devicePixelRatio || 1);
  canvas.width = w * scale;
  canvas.height = h * scale;
  const c = canvas.getContext("2d");
  c.scale(scale, scale);
  const rgb = getComputedStyle($("#hero")).getPropertyValue("--ring"),
    tint = (a) => "rgba(" + rgb + "," + a + ")";
  const cx = w * 0.77,
    cy = h / 2,
    r = $("#toggle").clientWidth / 2 + 21;
  const fade = c.createLinearGradient(w * 0.22, 0, w, 0);
  fade.addColorStop(0, tint(0));
  fade.addColorStop(0.4, tint(0.37));
  fade.addColorStop(0.74, tint(0.78));
  fade.addColorStop(1, tint(0.36));
  c.strokeStyle = fade;
  c.fillStyle = fade;
  for (let y = 7; y < h; y += 13)
    for (let x = w * 0.22; x < w; x += 13) {
      c.fillRect(x, y, 1, 1);
    }
  for (let j = 0; j < 52; j++) {
    const p = j / 51;
    c.beginPath();
    c.globalAlpha = 0.16 + 0.5 * Math.pow(p, 3);
    c.lineWidth = 0.8;
    for (let i = 0; i < 320; i++) {
      const t = i / 319,
        x = cx - w * 0.56 + t * w * 0.81;
      const y =
        cy +
        h *
          (0.07 +
            0.19 * Math.sin(10 * t + 2 * p) +
            0.37 * Math.cos(8 * t - 1.15 * p) +
            0.28 * (0.5 - p) +
            0.09 * Math.sin(19 * t + p));
      c.lineTo(x, y);
    }
    c.stroke();
  }
  c.globalAlpha = 1;
  for (const [radius, alpha] of [
    [r, 0.32],
    [r + 18, 0.15],
    [r + 47, 0.1],
    [r + 91, 0.07],
  ]) {
    c.lineWidth = 1;
    c.strokeStyle = tint(alpha);
    c.beginPath();
    c.arc(cx, cy, radius, 0, Math.PI * 2);
    c.stroke();
  }
  c.translate(cx, cy);
  for (let i = 0; i < 120; i++) {
    c.rotate(Math.PI / 60);
    c.fillStyle = tint(i % 5 === 0 ? 0.85 : 0.38);
    c.fillRect(-0.65, r - 3, 1.3, i % 5 === 0 ? 8 : 4);
  }
  for (const [angle, radius] of [
    [2.74, r + 18],
    [0.32, r + 47],
    [-0.65, r + 18],
    [-2.81, r + 91],
  ]) {
    c.fillStyle = tint(0.9);
    c.shadowBlur = 10;
    c.shadowColor = tint(0.9);
    c.beginPath();
    c.arc(
      radius * Math.cos(angle),
      radius * Math.sin(angle),
      2.6,
      0,
      Math.PI * 2,
    );
    c.fill();
  }
}
new ResizeObserver(draw).observe($("#hero"));

const invoke = window.__TAURI__?.core.invoke;
const clock = (sec) => new Date(sec * 1000).toLocaleTimeString("ru-RU");
let selected = 0,
  serial = 0,
  toastTimer,
  view,
  fetching = false,
  last = "",
  page = "home",
  initialized = false;
$("#remember").checked = localStorage.remember !== "false";
$(
  'input[value="' + (localStorage.full === "true" ? "full" : "quick") + '"]',
).checked = true;
const full = () => $('input[value="full"]').checked;
const choose = (id) => {
  selected = id;
  if ($("#remember").checked) localStorage.profile = view.names[id];
  else localStorage.removeItem("profile");
};
$("#remember").onchange = () => {
  localStorage.remember = $("#remember").checked;
  choose(selected);
};
$("#autorun").onchange = async () => {
  const box = $("#autorun");
  box.disabled = true;
  try {
    const enabled = await invoke("autorun", { enabled: box.checked });
    view.autorun = enabled;
    if (!enabled) localStorage.connect = "false";
    toast(enabled ? "Автозапуск включён" : "Автозапуск выключен");
  } catch (e) {
    toast(String(e));
  } finally {
    box.disabled = false;
    render();
  }
};
$("#connect").onchange = () => {
  localStorage.connect = $("#connect").checked;
  if ($("#connect").checked) {
    $("#remember").checked = true;
    localStorage.remember = "true";
    choose(selected);
  }
  render();
};
all("[name=scope]").forEach(
  (x) =>
    (x.onchange = () => {
      localStorage.full = full();
    }),
);
function toast(msg) {
  clearTimeout(toastTimer);
  $("#toast").textContent = msg;
  $("#toast").hidden = false;
  toastTimer = setTimeout(() => ($("#toast").hidden = true), 4200);
}
function modal(title, paragraphs, ok, action) {
  $("#modal-title").textContent = title;
  $("#message").replaceChildren(
    ...paragraphs.map((text) => {
      const p = document.createElement("p");
      p.textContent = text;
      return p;
    }),
  );
  $("#ok").textContent = ok || "Понятно";
  $(".actions .plain").hidden = !action;
  const d = $("dialog");
  d.returnValue = "cancel";
  d.onclose = () => {
    if (d.returnValue === "ok") action?.();
  };
  d.showModal();
}
const rights =
  "Для запуска winws2 и драйвера WinDivert нужны права администратора. Windows попросит подтвердить перезапуск менеджера. Текущий журнал при этом очистится, а локальный прокси остановится.";
$("#rights").onclick = () =>
  modal("Права доступа", [
    view?.admin ? "Менеджер уже запущен с правами администратора." : rights,
    "Для проверки доступности сервисов повышение прав не требуется.",
  ]);
$("#help").onclick = () =>
  modal("Как пользоваться", [
    "Нажмите «Проверить», чтобы узнать, открываются ли сайт YouTube, API Discord и изображения с двух CDN. Запросы идут напрямую, без прокси.",
    "«Подобрать» сравнит стратегии с подключением без Zapret. «Запустить» включит выбранный профиль вручную. Закрытие окна остановит его.",
    "Тест проверяет HTTPS. Он не оценивает воспроизведение видео, голос Discord или UDP. Другой VPN может повлиять на результат.",
  ]);
function navigate(dest) {
  page = dest;
  for (const s of all("section")) s.hidden = s.id !== page;
  for (const b of all("nav button")) {
    b.classList.toggle("selected", b.dataset.page === page);
    if (b.dataset.page === page)
      $("#title").textContent = b.title || b.textContent;
  }
  $("main").scrollTop = 0;
  if (view?.routing) $("#banner").hidden = page === "routing";
  if (page === "profiles") catalog();
  if (page === "tools") window.readStatus?.();
  if (page === "proxy") window.openProxy?.();
  if (page === "routing") window.openRoutes?.();
}
all("[data-page]").forEach((b) => (b.onclick = () => navigate(b.dataset.page)));
function catalog() {
  if (!view) return;
  const results = new Map(view.rows.map((r) => [r.id, r]));
  const box = $("#catalog");
  box.replaceChildren();
  const ids = view.names.map((_, i) => i);
  if (results.has(null)) ids.unshift(null);
  for (const id of ids) {
    const name = id === null ? "Без Zapret" : view.names[id];
    if (!name.toLowerCase().includes($("#filter").value.trim().toLowerCase()))
      continue;
    const r = results.get(id),
      item = document.createElement("div");
    item.className = "row" + (id === selected ? " current" : "");
    const title = document.createElement("b");
    title.textContent = name;
    if (id !== null && (id === view.winner || id === view.fastest)) {
      const label = document.createElement("small");
      label.textContent =
        id === view.winner
          ? "Выбор автоподбора"
          : "Минимальное время при 8 из 8";
      title.append(label);
    }
    const hits = document.createElement("span"),
      ms = document.createElement("span");
    hits.textContent = r ? r.total + "/8" : "—";
    ms.textContent = r?.avg != null ? r.avg + " мс" : "—";
    if (r)
      hits.title = services
        .map(([n], i) => n + " — " + r.hits[i] + "/2")
        .join("\n");
    item.append(title, hits, ms);
    if (id !== null) {
      const b = document.createElement("button");
      b.className = "link";
      b.textContent =
        id === view.active
          ? "Работает"
          : id === selected
            ? "Выбрана"
            : view.active != null
              ? "Переключить"
              : "Выбрать";
      b.disabled = !!view.task || selected === id;
      b.onclick = () => {
        if (view.active != null)
          modal(
            "Сменить стратегию?",
            [
              "Менеджер остановит текущую стратегию и попробует запустить " +
                name +
                ". При ошибке он попытается восстановить прежнюю.",
            ],
            "Переключить",
            () => execute("start", id),
          );
        else {
          choose(id);
          render();
          navigate("home");
        }
      };
      item.append(b);
    }
    box.append(item);
  }
  if (!box.children.length) {
    const p = document.createElement("p");
    p.className = "event";
    p.textContent = "Совпадений нет";
    box.append(p);
  }
}
$("#filter").oninput = catalog;
$("#copy").onclick = async () => {
  try {
    await navigator.clipboard.writeText(
      view.logs.map(([t, msg]) => clock(t) + "  " + msg).join("\n"),
    );
    toast("Журнал скопирован");
  } catch {
    toast("Не удалось скопировать. Выделите текст в журнале.");
  }
};
function render() {
  const v = view,
    busy = !!v.task,
    on = v.active != null,
    auto = v.task === "auto",
    probe = v.task === "probe",
    external = v.external;
  const updating = v.task === "update";
  $("#autorun").checked = v.autorun;
  $("#connect").checked = v.autorun && localStorage.connect === "true";
  $("#connect").disabled = !v.autorun || updating;
  $("#remember").disabled = $("#connect").checked || updating;
  $("#update").textContent = v.update;
  all(".tag").forEach((el) => (el.textContent = v.version));
  $(".version").title = v.update;
  $(".count").textContent = v.names.length || "…";
  if (!updating && !initialized) {
    initialized = true;
    const saved = v.names.indexOf(localStorage.profile);
    selected = Math.max(0, saved);
    if (v.login && $("#connect").checked && !external) {
      if (saved === -1)
        toast("Сохранённая стратегия не найдена. Выберите профиль вручную.");
      else setTimeout(() => execute("start", saved), 0);
    }
  }
  if (on) choose(v.active);
  if (!on && v.fastest != null && v.summary && v.serial !== serial)
    choose(v.fastest);
  $("#profile").textContent = updating ? "Обновление…" : v.names[selected];
  $("#chosen").disabled = updating;
  $("#rights span").textContent = v.admin ? "Администратор" : "Обычный режим";
  $("#rights").classList.toggle("admin", v.admin);
  if ($("#hero").classList.contains("on") !== on) {
    $("#hero").classList.toggle("on", on);
    draw();
  }
  $("#status").textContent = auto
    ? "Идёт подбор"
    : v.task === "start"
      ? "Запуск Zapret"
      : v.task === "stop"
        ? "Остановка Zapret"
        : on
          ? "Zapret включён"
          : v.routing
            ? "Работает роутинг Xray"
          : v.managed
            ? "Служба запущена"
            : external
              ? "Сторонний Zapret"
              : "Zapret выключен";
  $("#toggle span").textContent = updating
    ? "Обновление…"
    : on
      ? "Остановить"
      : "Запустить";
  $("#toggle").disabled = busy || v.routing || (!on && external);
  $("#probe").disabled = busy;
  $("#probe span").textContent = probe ? "Проверяем" : "Проверить";
  $("#probe i").classList.toggle("busy", probe);
  all(".auto").forEach((b) => (b.disabled = busy || external || v.routing));
  $("#progress").hidden = !auto;
  $("#phase").textContent = v.cancelling
    ? "Отмена подбора…"
    : v.phase + " · " + v.done + " из " + v.total + " замеров";
  $("#cancel").disabled = v.cancelling;
  $("progress").max = v.total || 1;
  $("progress").value = v.done;
  let message = v.managed
    ? "Zapret работает как служба Windows. Управление доступно в разделе «Система»."
    : v.routing
      ? "Работает роутинг Xray. Управление доступно на вкладке «Роутинг»."
    : external
      ? "Работает другой экземпляр Zapret. Для запуска или подбора остановите его в исходной программе."
      : v.error && !busy
        ? v.notice
        : "";
  $("#banner").className = "warn";
  if (!message && !busy && v.summary) {
    message = v.summary;
    $("#banner").className = "";
  }
  if (!message && v.pending)
    message =
      "Фильтры сохранены. Остановите и запустите Zapret, чтобы их применить.";
  $("#banner").textContent = message;
  $("#banner").hidden = !message;
  if (page === "routing" && v.routing) $("#banner").hidden = true;
  all(".service").forEach((el, i) => {
    const p = auto ? null : v.probes?.[i],
      mark = el.querySelector(".mark");
    el.title = p?.detail || "";
    el.querySelector(".duration").textContent =
      probe || p?.ms == null ? "—" : p.ms + " мс";
    mark.textContent = probe
      ? "Проверка…"
      : !p
        ? "Нет данных"
        : p.ms != null
          ? "Доступен"
          : "Недоступен";
    mark.className =
      "mark" + (probe || !p ? "" : p.ms != null ? " good" : " bad");
  });
  $("#stamp").textContent =
    v.measured && !auto
      ? "Проверено в " + clock(v.measured) + " · HTTPS, полное время запроса"
      : "";
  $("#pid").textContent = on ? "Процесс winws2.exe · PID " + v.pid : "";
  $("#events").replaceChildren(
    ...[...v.logs].reverse().map(([time, msg]) => {
      const row = document.createElement("div");
      row.className = "event";
      const t = document.createElement("time");
      t.textContent = clock(time);
      row.append(t, msg);
      return row;
    }),
  );
  if (page === "profiles") catalog();
  window.updateControls?.(v);
  if (v.serial !== serial) {
    serial = v.serial;
    if (!v.error && !v.notice.startsWith("Доступно")) toast(v.notice);
  }
}
async function refresh() {
  if (fetching || !invoke) return;
  fetching = true;
  try {
    const next = await invoke("snapshot"),
      key = JSON.stringify(next);
    if (key !== last) {
      view = next;
      render();
      last = key;
    }
  } catch (e) {
    $("#banner").textContent = String(e);
    $("#banner").hidden = false;
    last = "";
  } finally {
    fetching = false;
  }
}
async function execute(action, id = selected) {
  if (!invoke || !view) return;
  try {
    await invoke("execute", { action, id, full: full() });
    await refresh();
  } catch (e) {
    toast(String(e));
  }
}
$("#probe").onclick = () => execute("probe");
$("#toggle").onclick = () => {
  if (view?.active != null) return execute("stop");
  if (view?.admin) return execute("start");
  modal(
    "Запустить Zapret?",
    [
      rights,
      "Будет запущена стратегия " +
        $("#profile").textContent +
        ". Файлы движка сохранятся в Program Files.",
    ],
    "Продолжить",
    () => execute("start"),
  );
};
for (const b of all(".auto"))
  b.onclick = () => {
    const text = [
      "Сначала измерим доступность без Zapret, затем проверим " +
        (full() ? "все стратегии (" + view.names.length + ")" : "6 стратегий") +
        ". На время проверки соединения могут прерываться.",
      "Для каждого варианта выполним по два HTTPS-запроса к четырём адресам. Включим профиль только при улучшении без потерь по другим адресам. При отмене вернём прежний режим.",
    ];
    if (!view?.admin) text.push(rights);
    modal("Автоподбор стратегии", text, "Начать подбор", () => execute("auto"));
  };
$("#cancel").onclick = () => invoke("cancel").catch((e) => toast(String(e)));
if (invoke) {
  refresh();
  setInterval(refresh, 650);
} else {
  $("#banner").textContent =
    "Для управления движком откройте Zapret Manager.exe.";
  $("#banner").hidden = false;
  all(".auto,#toggle,#probe").forEach((b) => (b.disabled = true));
}
