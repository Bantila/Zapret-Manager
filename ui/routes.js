"use strict";
(() => {
  const e = name => $("#rt-" + name);
  const api = (action, fields = {}) => invoke("route_command", { request: {action, ...fields} });
  const targets = {direct:"Напрямую", zapret:"Zapret", block:"Блокировать"};
  const kinds = {domain:"Домен и поддомены", exact:"Точный домен", process:"Приложения", ip:"IP и сети", geosite:"GeoSite", geoip:"GeoIP"};
  const popular = ["discord","youtube","telegram","openai","anthropic","instagram","spotify","steam",
    "epicgames","riot","roblox","category-games","twitch","github","twitter","whatsapp","google","netflix"];
  const rule = (name,kind,values,target) => ({name,kind,values,target,enabled:true,network:"",ports:"",app:""});
  const blank = name => ({name, rules:[], fallback:"direct", strategy:"General", tun:true, port:10809});
  function defaults(){
    const profile = blank("Основной");
    profile.rules.push(rule("Discord","process","Discord.exe\nDiscordPTB.exe\nDiscordCanary.exe","zapret"),
      rule("Discord в браузере","geosite","discord","zapret"));
    return {selected:0,profiles:[profile]};
  }
  let book, data, dirty=false, busy=false, active=null, editIndex=null, draft, apps=[], conflict="", tab="rules", drag;
  const current = () => book.profiles[book.selected];
  e("power").disabled=e("mode").disabled=true;
  const el = (tag,text,cls) => {
    const n=document.createElement(tag);
    if(text!=null)n.textContent=text;
    if(cls)n.className=cls;
    return n;
  };
  function button(text,cls,act,title){
    const b=el("button",text,cls);
    b.type="button";b.onclick=act;
    if(title){b.title=title;b.setAttribute("aria-label",title)}
    return b;
  }
  const lines = text => text.split(/\r?\n/).map(x=>x.trim()).filter(Boolean);
  function output(key){
    const node=data.nodes.find(n=>n.key===key);
    return targets[key] || (node ? node.source+" → "+node.name : "Узел недоступен · блокировка");
  }
  function options(select,key){
    const opts=Object.entries(targets).map(([v,label])=>new Option(label,v));
    if(!targets[key]&&!data.nodes.some(n=>n.key===key))opts.push(new Option(output(key),key));
    for (const n of data.nodes) opts.push(new Option(outputLabel(n),n.key));
    select.replaceChildren(...opts);
    select.value=key;
  }
  const outputLabel=n=>n.source+" → "+n.name+" · "+n.protocol+" · "+n.host+":"+n.port;
  function notice(msg="",bad=false){
    e("message").textContent=msg;e("message").hidden=!msg;
    e("message").classList.toggle("rt-warn",bad);
  }
  async function run(fn,progress){
    if (busy) return;
    busy=true;$("#routing").inert=true;
    if(progress)notice(progress);
    try {await fn()}catch(err){notice(String(err),true)}
    finally {busy=false;$("#routing").inert=false}
  }
  function head(){
    if(!book)return;
    e("power").disabled=e("mode").disabled=false;
    const p=current();
    e("mode").value=p.tun?"tun":"local";
    e("port").hidden=p.tun;e("port").value=p.port;
    e("state").textContent=active ? "Запущен · "+active.profile : "Роутинг выключен";
    e("mode-info").textContent=active ? (active.tun?"Xray TUN · Windows":"SOCKS5 · 127.0.0.1:"+active.port) :
      p.tun ? "Xray будет распределять трафик Windows." : "Только программы с SOCKS5 на 127.0.0.1:"+p.port;
    e("power").className=active?"btn danger":"btn primary";
    e("power").querySelector("span").textContent=active?"Остановить":"Включить";
    $('nav [data-page="routing"]').classList.toggle("running",!!active);
    e("conflict").hidden=!!active||!p.tun||!conflict;
    e("conflict").textContent=conflict;
    e("save").disabled=!dirty;
    e("save").textContent=dirty?"Сохранить •":"Сохранено";
    e("verify").disabled=!!active;
    e("note").textContent=active ? "Для применения изменений остановите роутинг и включите его снова." :
      "Стратегия выхода Zapret · "+p.strategy+". Серверы добавляются на вкладке «Прокси».";
  }
  function changed(){
    dirty=true;notice();e("result").textContent="";head();
  }
  function move(a,b){
    const rows=current().rules;
    if(!Number.isInteger(a)||a===b||b<0||b>=rows.length)return;
    rows.splice(b,0,rows.splice(a,1)[0]);changed();draw();
  }
  function draw(){
    const p=current();
    e("workspace").hidden=false;
    e("profile").replaceChildren(...book.profiles.map((v,i)=>new Option(v.name,String(i))));
    e("profile").selectedIndex=book.selected;
    options(e("fallback"),p.fallback);
    e("list").replaceChildren(...p.rules.map((r,i)=>{
      const row=el("div",null,"rt-rule"+(r.enabled?"":" muted"));
      row.draggable=true;
      row.ondragstart=ev=>{drag=i;ev.dataTransfer.setData("text/plain",String(i))};
      row.ondragover=ev=>{if(drag!=null){ev.preventDefault();row.classList.add("over")}};
      row.ondragleave=()=>row.classList.remove("over");
      row.ondragend=()=>{drag=null;all(".rt-rule").forEach(n=>n.classList.remove("over"))};
      row.ondrop=ev=>{ev.preventDefault();move(drag,i);drag=null};
      const check=el("input");check.type="checkbox";check.checked=r.enabled;
      check.setAttribute("aria-label","Включить правило "+r.name);
      check.onchange=()=>{r.enabled=check.checked;changed();draw()};
      const values=lines(r.values);
      const summary=button("","rt-name",()=>editor(i));
      const extra=[r.app,r.network?.toUpperCase(),r.ports].filter(Boolean).join(" · ");
      const sub=kinds[r.kind]+" · "+values[0]+(values.length>1?" +"+(values.length-1):"")+(extra?" · "+extra:"");
      summary.append(el("strong",r.name),el("small",sub));
      summary.title=r.name+"\n"+sub;
      const name=output(r.target);
      const out=button(name,"rt-out",()=>editor(i),"Изменить выход · "+name);
      out.dataset.kind=targets[r.target]?r.target:data.nodes.some(n=>n.key===r.target)?"vpn":"lost";
      const up=button("↑","rt-shift",()=>move(i,i-1),"Выше"),down=button("↓","rt-shift",()=>move(i,i+1),"Ниже");
      up.disabled=i===0;down.disabled=i+1===p.rules.length;
      row.append(el("span",String(i+1),"rt-order"),check,summary,out,up,down);
      return row;
    }));
    if(!p.rules.length)e("list").append(el("p","Добавьте правило для приложения, адреса или группы сервисов.","rt-panel"));
    head();showTab(tab);
  }
  function showTab(next){
    tab=next;
    all("[data-rt]").forEach(b=>{
      e(b.dataset.rt).hidden=b.dataset.rt!==tab;
      b.classList.toggle("selected",b.dataset.rt===tab);
    });
    e("add").hidden=tab!=="rules";
    if(tab==="events")events();
    window.routingPage?.(tab);
  }
  function events(){
    const list=active?.events||[];
    e("events").replaceChildren(...list.map(([ts,line])=>{
      const [dest,id]=line.split(" → ");
      const row=el("div",null,"rt-event");
      row.append(el("time",clock(ts)),el("span",dest),el("strong",output(id)));
      return row;
    }));
    if(!list.length)e("events").append(el("p",active?"Новых подключений пока нет.":"Включите роутинг, чтобы увидеть последние 60 подключений."));
  }
  async function scanNetwork(){
    try{
      const info=await api("network");
      conflict=info.conflicts.length ? "Конфликт TUN · "+info.conflicts.join(", ")+". Проверьте сетевые интерфейсы и другие VPN перед запуском.": "";
      head();
    }catch{ /* The launch path repeats the mandatory check. */ }
  }
  function load(reset=false){
    return run(async()=>{
      if(!invoke)throw "Откройте Zapret Manager.exe";
      const fresh=await api("load");
      if(!book||reset||!dirty){
        book=fresh.book||defaults();
        dirty=!fresh.book;
      }else fresh.revision=data.revision;
      data=fresh;active=fresh.active;
      e("result").textContent="";
      notice();draw();
      if(fresh.catalogError) notice(fresh.catalogError+" Откройте «Базы» и обновите источники.",true);
      if(!active)scanNetwork();
    },"Загрузка профилей…");
  }
  window.openRoutes=()=>load();
  function choices(){
    const kind=e("kind").value;
    const code=kind==="geosite"||kind==="geoip";
    e("picker").hidden=!code&&kind!=="process";
    e("process-tools").hidden=kind!=="process";
    e("only-app").hidden=kind==="process";
    e("format").textContent=({domain:"Домен или URL",exact:"Точный адрес сайта",ip:"IPv4, IPv6 или CIDR",process:"Имя или путь к EXE",geosite:"Группы доменов",geoip:"Группы сетей"})[kind]+" · по одному в строке";
    e("values").placeholder=({process:"game.exe",domain:"example.org",exact:"store.example.org",ip:"192.0.2.0/24",geosite:"youtube",geoip:"telegram"})[kind];
    if(e("picker").hidden)return;
    const catalog=code?data[kind]:apps;
    e("find").placeholder=code?"Поиск по группам · "+catalog.length:"Поиск запущенных программ или укажите EXE ниже";
    const term=e("find").value.toLowerCase().trim();
    const rows=term ? catalog.filter(x=>x.toLowerCase().includes(term)) :
      kind==="geosite"?popular.filter(x=>catalog.includes(x)):catalog;
    const set=new Set(lines(e("values").value));
    const picks=rows.slice(0,kind==="process"?500:80).map(x=>{
      const item=button(code?x:x.split("\\").pop(),set.has(x)?"picked":"",()=>{
        if(set.has(x))set.delete(x);else set.add(x);
        e("values").value=[...set].join("\n");
        if(!e("name").value)e("name").value=code?x:x.split("\\").pop();
        choices();
      },x);
      return item;
    });
    e("choices").replaceChildren(...picks);
    if(!rows.length)e("choices").append(el("small","Нет совпадений"));
  }
  function setKind(){
    e("find").value="";choices();
    if(e("kind").value==="process")refreshApps();
  }
  async function refreshApps(){
    e("refresh-apps").disabled=true;
    e("choices").textContent="Поиск программ…";
    try {apps=await api("apps");choices()}
    catch(err){e("choices").textContent=String(err)}
    finally{e("refresh-apps").disabled=false}
  }
  e("refresh-apps").onclick=refreshApps;
  e("exe").onclick=async()=>{
    try{
      const files=await api("browse_exe");
      if(!files?.length||!e("editor").open)return;
      e("values").value=[...new Set([...lines(e("values").value),...files])].join("\n");
      if(!e("name").value)e("name").value=files[0].split("\\").pop();
      choices();
    }catch(err){e("invalid").textContent=String(err)}
  };
  function nodes(){
    const term=e("find-node").value.toLowerCase().trim();
    const list=e("node-list");
    list.hidden=!term;
    list.replaceChildren(...data.nodes.filter(n=>(outputLabel(n)+" "+n.transport).toLowerCase().includes(term)).slice(0,40).map(n=>
      button(outputLabel(n)+" · "+n.core,"",()=>{e("target").value=n.key;e("find-node").value="";nodes()})));
    if(!list.childElementCount)list.append(el("small","Нет совпадений"));
  }
  function editor(i,template){
    editIndex=i;
    const profile=i==="profile"||i==="new";
    const p=current();
    const d=e("editor");
    e("invalid").textContent="";
    e("profile-options").hidden=!profile;
    e("conditions").hidden=profile;
    e("name").value="";
    e("delete").hidden=i===-1||i==="new"||(profile&&book.profiles.length===1);
    e("copy-profile").hidden=i!=="profile";
    e("caption").textContent=profile?(i==="new"?"Новый профиль":"Параметры профиля"):(i===-1?"Новое правило":"Изменить правило");
    if(profile){
      e("strategy").replaceChildren(...data.strategies.map(s=>new Option(s,s)));
      e("strategy").value=i==="new"?"General":p.strategy;
      if(i==="profile")e("name").value=p.name;
    }else{
      draft=i===-1?(template||rule("","domain","","direct")):p.rules[i];
      for(const field of ["name","kind","values","app","ports"])e(field).value=draft[field]||"";
      e("net").value=draft.network||"";
      e("more").open=!!(draft.app||draft.ports||draft.network);
      options(e("target"),draft.target);
      e("find-node").hidden=!data.nodes.length;
      e("find-node").value="";
      nodes();setKind();
    }
    d.showModal();
  }
  function finish(){
    e("editor").close();changed();showTab("rules");draw();
  }
  e("editor-form").onsubmit=async ev=>{
    ev.preventDefault();
    const name=e("name").value.trim();
    const p=current();
    if(!name){e("invalid").textContent="Укажите название";return}
    if(editIndex==="profile"||editIndex==="new"){
      if(editIndex==="new"){book.profiles.push(blank(name));book.selected=book.profiles.length-1}
      current().name=name;current().strategy=e("strategy").value;
    }else{
      const r={...draft,name,kind:e("kind").value,values:lines(e("values").value).join("\n"),
        ports:e("ports").value.replace(/\s/g,""),network:e("net").value,
        app:e("kind").value==="process"?"":e("app").value.trim(),target:e("target").value};
      if(!r.values){e("invalid").textContent="Добавьте хотя бы одно условие";return}
      const i=editIndex===-1?p.rules.length:editIndex;
      const check=structuredClone(book);
      check.profiles[book.selected].rules[i]=r;
      e("accept").disabled=true;
      try{await api("test",{book:check,probe:{host:"example.org",app:"",network:"tcp",port:443}})}
      catch(err){e("invalid").textContent=String(err);return}
      finally{e("accept").disabled=false}
      if(!e("editor").open)return;
      p.rules[i]=r;
    }
    finish();
  };
  e("close").onclick=()=>e("editor").close();
  e("delete").onclick=()=>{
    if(editIndex==="profile"){
      const i=book.selected;
      e("editor").close();
      modal("Удалить профиль?",[book.profiles[i].name+" и все его правила будут удалены после сохранения."],"Удалить",()=>{
        book.profiles.splice(i,1);book.selected=0;finish();
      });return;
    }
    current().rules.splice(editIndex,1);finish();
  };
  e("copy-profile").onclick=()=>{
    const copy=structuredClone(current());copy.name+=" · копия";
    book.profiles.push(copy);book.selected=book.profiles.length-1;finish();
  };
  e("kind").onchange=()=>{e("values").value="";setKind()};
  e("find").oninput=choices;e("values").oninput=choices;
  e("find-node").oninput=nodes;
  all("[data-rt]").forEach(b=>b.onclick=()=>showTab(b.dataset.rt));
  all("[data-preset]").forEach(b=>b.onclick=()=>{
    if(b.dataset.preset==="sites")showTab("services");
    else editor(-1,rule("","process","","zapret"));
  });
  window.routesUI={e,api,el,button,rule,blank,lines,editor,showTab,options,output,notice,targets,
    data:()=>data,book:()=>book,current,apply:b=>{book=b;changed();showTab("rules");draw()},
    refreshTags:async()=>{
      if(!data)return;
      const r=await api("catalog");
      data.geosite=r.geosite;data.geoip=r.geoip;
      if(tab==="services"||tab==="import")window.routingPage?.(tab);
    }};
  e("add").onclick=()=>editor(-1);
  e("new").onclick=()=>editor("new");
  e("options").onclick=()=>editor("profile");
  e("profile").onchange=()=>{book.selected=e("profile").selectedIndex;changed();draw()};
  e("mode").onchange=()=>{current().tun=e("mode").value==="tun";changed()};
  e("port").onchange=()=>{current().port=e("port").valueAsNumber||0;changed()};
  e("fallback").onchange=()=>{current().fallback=e("fallback").value;changed()};
  e("reset").onclick=()=>dirty?modal("Перечитать профили?",["Несохранённые изменения будут потеряны."],"Перечитать",()=>load(true)):load(true);
  e("test").onsubmit=ev=>{
    ev.preventDefault();
    run(async()=>{
      const probe={host:e("q-host").value,app:e("q-app").value,network:e("q-net").value,port:e("q-port").valueAsNumber};
      const r=await api("test",{book,probe});
      notice();e("result").textContent=r.name+" → "+output(r.target);
    });
  };
  e("test").oninput=()=>{e("result").textContent=""};
  const payload=()=>({book,revision:data.revision});
  async function save(){
    data.revision=await api("save",payload());dirty=false;head();
  }
  e("save").onclick=()=>run(async()=>{await save();notice("Профили сохранены")});
  e("verify").onclick=()=>run(async()=>{
    const r=await api("verify",payload());
    notice("Проверены конфигурации Xray и вспомогательных процессов ("+r.cores+"). Трафик не переключался. "+r.warnings.join(" "),!!r.warnings.length);
  },"Проверка конфигураций…");
  e("power").onclick=()=>{
    if(active)return run(async()=>{
      await api("stop");active=null;head();events();notice("Роутинг остановлен");scanNetwork();refresh();
    },"Остановка…");
    const p=current();
    const exits=new Set([p.fallback,...p.rules.filter(r=>r.enabled).map(r=>r.target)]);
    const admin=(exits.has("zapret")||p.tun)&&!view?.admin;
    run(async()=>{
      if(p.tun){
        const info=await api("network");
        conflict=info.conflicts.length?"Конфликт TUN · "+info.conflicts.join(", ")+". Проверьте сетевые интерфейсы и другие VPN перед запуском.":"";
        head();if(conflict){notice();return}
      }
      notice();
      const details=[p.tun?"Xray создаст временный TUN и изменит маршруты Windows на время работы. При остановке туннеля трафик вернётся к системным маршрутам.":
        "Подключите программы к SOCKS5 на 127.0.0.1:"+p.port+". Приложения без прокси продолжат работать как раньше."];
      if(exits.has("zapret"))details.push("Для выхода Zapret будет запущен отдельный winws2 со стратегией "+p.strategy+". Режим экспериментальный.");
      for(const key of exits){
        const node=data.nodes.find(n=>n.key===key);
        if(node?.transport.includes("без проверки TLS"))details.push(node.name+" — отключена проверка сертификата.");
        if(!targets[key]&&!node)details.push("Недоступный выход будет блокировать совпавшие подключения.");
      }
      if(admin)details.push("Сохраню профиль и перезапущу менеджер с повышением прав. После перезапуска нажмите «Включить» ещё раз.");
      else if(dirty)details.push("Изменения профиля будут сохранены.");
      modal(admin?"Нужны права администратора":"Включить «"+p.name+"»?",details,admin?"Перезапустить":"Включить",()=>run(async()=>{
        if(dirty)await save();
        if(admin){await execute("routes");notice();return}
        active=await api("start",payload());head();events();notice(active.warnings.join(" "),true);refresh();
      },"Подготовка профиля…"));
    },"Проверка сети…");
  };
  setInterval(async()=>{
    if(!active||busy)return;
    const prev=active;
    try{
      const s=await api("status");
      if(active!==prev||busy)return;
      active=s;
      if(!active){head();notice("Роутинг завершился. Проверьте журнал.",true)}
      if(page==="routing"&&tab==="events")events();
    }catch{ /* A concurrent import may hold the client lock. */ }
  },2000);
})();
