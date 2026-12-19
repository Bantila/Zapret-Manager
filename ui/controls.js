"use strict";
(() => {
  const modeLabels = {
    disabled: "Выключен",
    tcp: "Только TCP",
    udp: "Только UDP",
    all: "TCP + UDP",
  };
  const ipLabels = {
    any: "все IP",
    loaded: "список IP",
    none: "IPSet отключён",
  };
  const defaultFilters = {
    game: "disabled",
    tcp: "1024-65535",
    udp: "1024-65535",
    ipset: "none",
    ws: "ws-disorder",
    discord: "",
    games: "",
  };
  let saved = "",
    dirty = false,
    opened = false,
    toolBusy = false,
    status = null;
  const keys = ["tcp", "udp", "ipset", "ws", "discord", "games"];
  const theme = () => {
    const light = document.documentElement.classList.contains("light");
    const label = light ? "Тёмная тема" : "Светлая тема";
    $("#theme").title = label;
    $("#theme").setAttribute("aria-label", label);
    draw();
  };
  $("#theme").onclick = () => {
    localStorage.theme = document.documentElement.classList.toggle("light")
      ? "light"
      : "dark";
    theme();
  };
  theme();
  function hint() {
    const game = $('input[name="game"]:checked').value,
      ip = $("#ipset").value;
    $("#tcp").disabled = !["tcp", "all"].includes(game);
    $("#udp").disabled = !["udp", "all"].includes(game);
    $("#sync-ports").disabled = game !== "all";
    const warning = $("#ip-warning");
    warning.hidden = ip !== "any" && (game === "disabled" || ip !== "none");
    warning.textContent =
      ip === "any"
        ? "Фильтр затронет все IP-адреса на выбранных портах. Это может повлиять на другие приложения."
        : "Игровым правилам нужен IPSet. Выберите «Сети из списка», чтобы обрабатывать игровой трафик.";
    $("#save-state").textContent = dirty
      ? "Есть несохранённые изменения"
      : "Изменения применятся при следующем запуске стратегии или переустановке службы.";
  }
  function loadForm(f) {
    $('input[name="game"][value="' + f.game + '"]').checked = true;
    keys.forEach((k) => ($("#" + k).value = f[k]));
    dirty = false;
    hint();
  }
  function edited() {
    dirty = true;
    hint();
  }
  $("#filter-form").oninput = edited;
  $("#sync-ports").onclick = () => {
    $("#udp").value = $("#tcp").value;
    edited();
  };
  $("#reset-filters").onclick = () => {
    loadForm(defaultFilters);
    edited();
  };
  async function configure(f) {
    try {
      await invoke("configure", { settings: f });
      saved = "";
      if (page === "filters") localStorage.gameLinked = "false";
      await refresh();
      toast("Настройки сохранены");
      return true;
    } catch (e) {
      toast(String(e));
      return false;
    }
  }
  $("#filter-form").onsubmit = async (e) => {
    e.preventDefault();
    const f = { ...view.filters, game: $('input[name="game"]:checked').value };
    for (const k of keys) f[k] = $("#" + k).value;
    if (f.game !== "disabled" && f.ipset === "none") {
      modal(
        "Игровой фильтр без списка",
        [
          "При отключённом IPSet игровые правила не охватят обычные адреса. Включить список сетей Flowseal вместе с игровым режимом?",
        ],
        "Включить список",
        () => configure({ ...f, ipset: "loaded" }),
      );
      return;
    }
    if (f.ipset === "any" && view.filters.ipset !== "any") {
      modal(
        "Обрабатывать все IP-адреса?",
        [
          "Фильтрация на выбранных портах может затронуть приложения, не относящиеся к играм.",
        ],
        "Сохранить",
        () => configure(f),
      );
      return;
    }
    await configure(f);
  };
  $("#game-switch").onclick = () => {
    if (dirty) {
      navigate("filters");
      toast("Сначала сохраните изменения фильтров");
      return;
    }
    const f = { ...view.filters };
    if (f.game !== "disabled") {
      localStorage.gameMode = f.game;
      f.game = "disabled";
      if (localStorage.gameLinked === "true") f.ipset = "none";
      configure(f).then((ok) => {
        if (ok) localStorage.gameLinked = "false";
      });
    } else {
      f.game = ["all", "tcp", "udp"].includes(localStorage.gameMode)
        ? localStorage.gameMode
        : "all";
      const linked = f.ipset === "none";
      if (linked) f.ipset = "loaded";
      const start = () =>
        configure(f).then((ok) => {
          if (ok) localStorage.gameLinked = String(linked);
        });
      if (linked)
        modal(
          "Включить игровой режим?",
          [
            "Для игровых правил будет включён список IPSet Flowseal. Включатся также остальные правила, использующие этот список.",
            modeLabels[f.game] +
              " · диапазоны можно изменить в разделе «Фильтры».",
          ],
          "Включить",
          start,
        );
      else start();
    }
  };
  $("#auto-update").onchange = async () => {
    if (dirty) {
      $("#auto-update").checked = view.filters.updates;
      toast("Сначала сохраните изменения фильтров");
      return;
    }
    if (
      !(await configure({
        ...view.filters,
        updates: $("#auto-update").checked,
      }))
    )
      $("#auto-update").checked = view.filters.updates;
  };
  function updateStatus(r) {
    status = r;
    $("#svc-status").textContent =
      ["Не установлена", "Остановлена", "Запуск", "Остановка", "Работает"][
        r.state
      ] || "Переход";
    $("#svc-profile").textContent = r.profile || "—";
    $("#driver-status").textContent = r.driver;
    $("#unload").hidden = !r.can_unload;
    const running = r.state === 4,
      other = r.state > 0 && !r.owned;
    $("#svc-desc").textContent = other
      ? "Служба установлена другой программой. Менеджер её не изменяет."
      : "Служба стартует вместе с Windows и продолжает работу после закрытия окна. Для применения новых настроек или версии переустановите службу.";
    $("#install").hidden = other;
    $("#install").textContent = r.state ? "Переустановить" : "Установить";
    $("#remove").hidden = $("#svc-toggle").hidden = !r.owned;
    $("#svc-toggle").textContent = running ? "Остановить" : "Запустить";
  }
  async function run(action, quiet = false) {
    if (toolBusy || !view || view.task) return;
    toolBusy = true;
    const trigger = $('[data-tool="' + action + '"]');
    if (trigger) trigger.disabled = true;
    try {
      const r = await invoke("tool", { action, id: selected });
      updateStatus(r);
      await refresh();
      if (action === "hosts" || action === "diagnose") {
        const hosts = action === "hosts";
        $("#report-title").textContent = hosts
          ? "Отсутствующие записи hosts"
          : "Диагностика";
        $("#report-text").textContent =
          r.text || "Все записи Flowseal уже есть в hosts.";
        $("#report").hidden = false;
        $("#explore").hidden = !hosts;
        $("#copy-report").hidden = !r.text;
        $("#report").scrollIntoView({ block: "nearest" });
      } else if (!quiet) toast(r.text || "Статус обновлён");
    } catch (e) {
      toast(String(e));
    } finally {
      toolBusy = false;
      if (trigger) trigger.disabled = false;
      updateControls(view);
    }
  }
  window.readStatus = () => run("status", true);
  function privileged(action, title, details) {
    if (!view.admin) {
      modal(
        "Права администратора",
        [
          "Для этого действия менеджер перезапустится с повышением прав. После перезапуска повторите действие в разделе «Система».",
        ],
        "Перезапустить",
        () => execute("tools"),
      );
      return;
    }
    modal(title, details, "Продолжить", () => run(action));
  }
  $("#install").onclick = () =>
    privileged("install", $("#install").textContent + " службу?", [
      "Профиль " +
        view.names[selected] +
        " будет работать с сохранёнными фильтрами и запускаться при старте Windows.",
      "Автозапуск стратегии через менеджер для этого не нужен. При переустановке действующая служба временно остановится.",
    ]);
  $("#unload").onclick = () =>
    privileged("unload", "Выгрузить WinDivert?", [
      "Менеджер проверит путь и попросит Windows остановить свой драйвер. Если его используют другие приложения, их сетевые функции могут прерваться.",
    ]);
  $("#remove").onclick = () =>
    privileged("remove", "Удалить службу?", [
      "Менеджер остановит и удалит свою службу zapret. Общий драйвер WinDivert и другие службы останутся на месте.",
    ]);
  $("#svc-toggle").onclick = () =>
    privileged(
      status?.state === 4 ? "stop_service" : "start_service",
      $("#svc-toggle").textContent + " службу?",
      ["Изменение затронет сетевые подключения этого компьютера."],
    );
  $("#original").onclick = () =>
    privileged("original", "Открыть service.bat?", [
      "Откроется оригинал в отдельной папке с копией фильтров. Изменения файлов в этой копии не синхронизируются с менеджером.",
      "Команды оригинала могут удалять службы и драйверы, завершать программы, менять параметры TCP и чистить кэш Discord. Выполняйте только нужные действия.",
    ]);
  $("#tests").onclick = () =>
    privileged("tests", "Запустить тесты Flowseal?", [
      "В отдельном окне PowerShell откроется оригинальный тест. Он запускает BAT-файлы, может менять параметры TCP и завершать процессы winws. До конца тестов не запускайте другие стратегии.",
    ]);
  $("#ip-update").onclick = () => {
    if (dirty) {
      toast("Сначала сохраните изменения фильтров");
      return;
    }
    modal(
      "Обновить список IPSet?",
      [
        "Список будет загружен из репозитория Flowseal и выбран режим «Сети из списка». Действующий процесс продолжит работу до перезапуска.",
      ],
      "Обновить",
      () => run("ipset"),
    );
  };
  for (const [id, action] of Object.entries({
    "service-refresh": "status",
    diagnose: "diagnose",
    hosts: "hosts",
    explore: "explore",
    "check-update": "update",
  })) {
    const el = $("#" + id);
    el.dataset.tool = action;
    el.onclick = () => run(action);
  }
  $("#copy-report").onclick = async () => {
    try {
      await navigator.clipboard.writeText($("#report-text").textContent);
      toast("Скопировано");
    } catch {
      toast("Выделите результат и нажмите Ctrl+C");
    }
  };
  function updateControls(v) {
    if (!v) return;
    const busy = !!v.task || toolBusy;
    all(
      "#tools button:not(#copy-report),#auto-update,#save-filters,#ip-update,#game-switch,#check-update",
    ).forEach((el) => (el.disabled = busy));
    $("#scan-info").textContent = full()
      ? "Все стратегии · " + v.names.length
      : "Быстрый · 6 стратегий";
    if (v.task === "update") return;
    const f = v.filters,
      signature = JSON.stringify(f);
    if (saved !== signature) {
      for (const [index, key] of ["discord", "games"].entries()) {
        const el = $("#" + key);
        el.replaceChildren(
          new Option("По умолчанию · " + v.originals[index], ""),
        );
        for (const name of v.fakes) el.add(new Option(name, name));
      }
      saved = signature;
      loadForm(f);
    }
    $("#ip-info").textContent = v.list_info;
    $("#auto-update").checked = f.updates;
    $("#game-switch").setAttribute(
      "aria-checked",
      String(f.game !== "disabled"),
    );
    $("#game-status").textContent =
      f.game === "disabled"
        ? "Выключен"
        : modeLabels[f.game] + " · " + ipLabels[f.ipset];
    $("#engine-info").textContent =
      "Игры — " + modeLabels[f.game] + ". YouTube WS — " + f.ws + ".";
    if (!opened) {
      opened = true;
      if (v.open_tools) navigate("tools");
      else if (v.open_routes) navigate("routing");
      else if (page === "tools") window.readStatus();
    }
  }
  window.updateControls = updateControls;
  if (view) updateControls(view);
  all('[name="scope"]').forEach((el) =>
    el.addEventListener("change", () => updateControls(view)),
  );
})();
