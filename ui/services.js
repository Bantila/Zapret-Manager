"use strict";
(() => {
  const ui=window.routesUI;
  const {e,api,el,button,rule,blank,lines,editor,showTab,options,notice,data,book,current,apply,refreshTags}=ui;
  const groups=[
    ["ru","Российские сайты","category-ru tld-ru located-in-ru available-only-in-ru","direct","Банки, госуслуги, сервисы РФ"],
    ["ai","Нейросети","category-ai-!cn category-ai-cn category-ai-ru openai anthropic google-gemini deepseek perplexity","direct","ChatGPT, Claude, Gemini, DeepSeek"],
    ["games","Игры и магазины","category-games steam epicgames riot roblox","zapret","Steam, Epic Games, Riot, Roblox"],
    ["video","Видео","youtube twitch netflix tiktok rutube","direct","YouTube, Twitch, Netflix, TikTok"],
    ["social","Социальные сети","category-social-media-!cn vk instagram twitter facebook","direct","ВКонтакте, Instagram, X"],
    ["dev","Разработка","category-dev github gitlab","direct","GitHub, GitLab, инструменты"],
    ["ads","Реклама и аналитика","category-ads-and-telemetry","block","Домены рекламы и телеметрии"],
    ["banks","Банки России","category-bank-ru","direct","Финансовые сервисы РФ"],
    ["gov","Госуслуги","category-gov-ru","direct","Государственные сайты"],
    ["ru-ip","Российские IP","ru","direct","Сети GeoIP","geoip"],
    ["lan","Локальные сети","private","direct","Частные IP-адреса","geoip"],
    ["discord-voice","Discord · голос","vernette-discord","zapret","UDP · 50000–50099","geoip","udp","50000-50099"],
    ["roblox-udp","Roblox · игровые сети","vernette-roblox","zapret","UDP · Vernette","geoip","udp"],
    ["blocked","Заблокированные сайты РФ","ru-ru-blocked","direct","Runet Freedom"],
    ["blocked-ip","Заблокированные IP РФ","ru-ru-blocked","direct","Runet Freedom","geoip"],
  ];
  const names={
    discord:"Discord",youtube:"YouTube",openai:"ChatGPT и OpenAI",anthropic:"Claude",deepseek:"DeepSeek","google-gemini":"Gemini",perplexity:"Perplexity",
    telegram:"Telegram",whatsapp:"WhatsApp",instagram:"Instagram",twitter:"X / Twitter",vk:"ВКонтакте",yandex:"Яндекс",mailru:"Mail.ru",ozon:"Ozon",
    spotify:"Spotify",twitch:"Twitch",netflix:"Netflix",tiktok:"TikTok",steam:"Steam",riot:"Riot Games",epicgames:"Epic Games",roblox:"Roblox",github:"GitHub",google:"Google",
  };
  function catalog(){
    const items=[];
    const seen=new Set();
    function add(id,name,values,target,description,kind="geosite",network="",ports=""){
      const tags=values.split(" ").filter(t=>cache[kind].has(t));
      if(!tags.length)return;
      if(tags.length===1)seen.add(kind+" "+tags[0]);
      const text=tags.join("\n");
      const index=current().rules.findIndex(r=>r.values===text&&r.kind===kind&&!r.app&&r.ports===ports&&r.network===network);
      const row={...rule(name,kind,text,target),network,ports};
      items.push({id,row,index,description,search:[name,description,id,values].join(" ").toLowerCase()});
    }
    const cache={geoip:new Set(data().geoip),geosite:new Set(data().geosite)};
    for(const g of groups)add(...g);
    for(const [id,name] of Object.entries(names))add(id,name,id,id==="discord"?"zapret":"direct","GeoSite · "+id);
    return {items,seen};
  }
  function edit(item){
    if(item)editor(item.index,item.row);
    else notice("Группа отсутствует. Обновите источники на вкладке «Базы».",true);
  }
  all("[data-category]").forEach(b=>b.onclick=()=>edit(catalog().items.find(i=>i.id===b.dataset.category)));
  let limit=60;
  function cards(){
    const term=e("service-search").value.trim().toLowerCase();
    const filter=e("service-filter").value;
    const {items,seen}=catalog();
    const result=[];
    if(filter==="popular"||filter==="all")result.push(...items.filter(i=>i.search.includes(term)));
    if(term||filter!=="popular"){
      for(const kind of ["geosite","geoip"]){
        if(!["popular","all",kind].includes(filter))continue;
        for(const tag of data()[kind]){
          if(!tag.includes(term)||(["popular","all"].includes(filter)&&seen.has(kind+" "+tag)))continue;
          const index=current().rules.findIndex(r=>r.kind===kind&&r.values===tag&&!r.app&&!r.ports&&!r.network);
          const voice=kind==="geoip"&&tag==="vernette-discord";
          const row=rule(tag,kind,tag,"direct");
          if(voice||kind==="geoip"&&tag==="vernette-roblox")row.network="udp";
          if(voice)row.ports="50000-50099";
          result.push({row,index,description:kind==="geoip"?"GeoIP · сети":"GeoSite · домены"});
          if(result.length>limit)break;
        }
      }
    }
    const list=e("cards");
    list.replaceChildren(...result.slice(0,limit).map(item=>{
      const b=button("","rt-card",()=>edit(item));
      const info=el("span");
      const existing=current().rules[item.index];
      info.append(el("strong",item.row.name),el("small",existing?(existing.enabled?"":"Выключено · ")+ui.output(existing.target):item.description));
      b.append(info,el("span",existing?"✓":"+"));
      b.title=item.row.values;
      return b;
    }));
    if(!result.length)list.append(el("p","Нет совпадений"));
    if(result.length>limit)list.append(button("Показать ещё","link",()=>{limit+=60;cards()}));
  }
  e("service-search").oninput=e("service-filter").onchange=()=>{limit=60;cards()};
  const providers={xtls:"Основная база Xray",dlc:"Домены V2Fly",loyal:"Loyalsoldier",meta:"MetaCubeX",ru:"Runet Freedom · Россия",refilter:"Re:filter",anti:"Антизапрет",vernette:"Vernette · приложения и игры",itdog:"ITDog · Россия"};
  let updating=false,feedData;
  const control=()=>({auto:e("daily").checked,selection:all("#rt-sources input:checked").map(c=>c.value)});
  function renderFeeds(response){
    if(!response)return;
    feedData=response;
    const {sources,state}=response;
    e("daily").checked=state.auto;
    e("sources").replaceChildren(...sources.map(([id,repo])=>{
      const row=el("label"),c=el("input"),title=el("div"),v=state.packs[id];
      c.type="checkbox";c.value=id;c.checked=state.selected.includes(id);c.onchange=prefs;
      title.append(el("strong",providers[id]),el("small",repo));
      const status=el("small",v?.checked?"Проверено "+new Date(v.checked*1000).toLocaleString("ru-RU"):(id==="xtls"?"Встроенная версия":"Не загружено"));
      if(v?.error)status.append(el("small",v.error,"rt-warn"));
      status.title=v?.version||"";
      row.append(c,title,status);return row;
    }));
    busyFeeds(updating);
  }
  function busyFeeds(b){
    updating=b;
    e("daily").disabled=e("download").disabled=b;
    all("#rt-sources input").forEach(i=>i.disabled=b);
    e("download").textContent=b?"Проверяем…":"Обновить выбранные";
  }
  async function prefs(){
    try{feedData=await api("save_feeds",control());e("feed-info").textContent="Настройки обновления сохранены"}
    catch(err){e("feed-info").textContent=String(err);renderFeeds(feedData)}
  }
  e("daily").onchange=prefs;
  async function update(manual=false){
    if(updating)return;
    try{
      if(!manual){
        const {state}=await api("feeds");
        if(!state.auto||Date.now()/1000-state.attempt<86400)return;
      }
      busyFeeds(true);
      e("feed-info").textContent="Загружаем базы. Можно продолжать работу.";
      const result=await api(manual?"update_feeds":"due_feeds",manual?control():{});
      renderFeeds(result);
      if(result.changed)await refreshTags();
      const errors=result.state.selected.filter(k=>result.state.packs[k]?.error);
      e("feed-info").textContent=errors.length?"Ошибок обновления · "+errors.length+". Прежние данные сохранены.":result.changed?"Каталог обновлён":"Новых версий нет";
    }catch(err){e("feed-info").textContent=String(err)}
    finally{busyFeeds(false)}
  }
  e("download").onclick=()=>update(true);
  if(invoke){setTimeout(()=>update(),12000);setInterval(()=>update(),1800000)}

  let imported=[], mappings=new Map();
  function preview(){
    const profile=imported[e("import-profile").selectedIndex];
    if(!profile)return;
    const {rules,fallback,warnings}=profile;
    const missing=new Set();
    for(const r of rules){
      if(r.kind==="geosite"||r.kind==="geoip")for(const code of lines(r.values)){
        if(!data()[r.kind].includes(code))missing.add(code);
      }
    }
    const ids=new Set([...rules.map(r=>r.target),fallback]);
    const old=mappings;
    mappings=new Map();
    const area=e("mapping");
    area.replaceChildren();
    for(const id of ids){
      if(id==="direct"||id==="block")continue;
      const label=el("label",id==="proxy"?"Вместо прокси Throne":id);
      const s=el("select");
      options(s,"direct");s.prepend(new Option("Выберите выход…",""));s.value=old.get(id)?.value||"";
      mappings.set(id,s);
      label.append(s);area.append(label);
    }
    const out=id=>ui.targets[id]||(id==="proxy"?"Прокси Throne":id);
    e("import-rows").replaceChildren(...rules.map(r=>{
      const row=el("div",null,"flex");
      const values=lines(r.values);
      row.append(el("span",(r.enabled?"":"Выкл. · ")+values[0]+(values.length>1?" +"+(values.length-1):"")),el("strong",out(r.target)));
      row.title=r.name+"\n"+r.values;return row;
    }),el("p","Всё остальное → "+out(fallback)));
    const note=e("import-note");
    note.textContent=warnings.length?"Пропущено · "+warnings.join(", "):"";
    if(missing.size){
      const ids=[...new Set([...missing].map(k=>k.split("-")[0]))];
      note.append(el("small","Нет групп · "+[...missing].join(", "),"rt-warn"));
      if(ids.every(id=>Object.hasOwn(providers,id))){
        note.append(button("Загрузить базы · "+ids.map(id=>providers[id]).join(", "),"link",async()=>{
          if(updating){notice("Обновление уже выполняется");return}
          try{
            const r=await api("feeds");
            renderFeeds({...r,state:{...r.state,selected:[...new Set([...r.state.selected,...ids])]}});
            showTab("feeds",true);
            await update(true);showTab("import");
            if(e("import-add").disabled)notice("Проверьте результаты обновления на вкладке «Базы».",true);
          }catch(err){notice(String(err),true)}
        }));
      }
    }
    e("append").disabled=!!missing.size||!rules.length;
    e("import-add").disabled=!!missing.size||(!rules.length&&warnings.some(w=>!w.includes("hijack-dns")));
    e("preview").hidden=false;
  }
  async function read(action){
    notice("Читаем правила…");
    try{
      const result=await api(action,{input:action==="throne_text"?e("link").value:""});
      notice();
      if(!result)return;
      e("link").value="";
      imported=result;mappings.clear();
      e("import-profile").replaceChildren(...result.map((v,i)=>new Option(v.name+" · правил "+v.rules.length+(v.id!=null?" · №"+v.id:""),String(i))));
      preview();
    }catch(err){notice(String(err),true)}
  }
  e("throne").onclick=()=>read("throne");
  e("file").onclick=()=>read("throne_file");
  e("read").onclick=()=>read("throne_text");
  e("import-profile").onchange=()=>{mappings.clear();preview()};
  async function accept(append){
    const src=imported[e("import-profile").selectedIndex];
    const b=structuredClone(book());
    const map=id=>mappings.get(id)?.value??id;
    const rules=src.rules.map(r=>({...r,target:map(r.target)}));
    if(rules.some(r=>!r.target)||(!append&&!map(src.fallback)))return notice("Выберите выход для прокси Throne.",true);
    if(append)b.profiles[b.selected].rules.push(...rules);
    else{b.selected=b.profiles.length;b.profiles.push({...blank(src.name||"Throne"),rules,fallback:map(src.fallback)})}
    const before=JSON.stringify(book());
    try{
      await api("test",{book:b,probe:{host:"example.org",app:"",network:"tcp",port:443}});
      if(JSON.stringify(book())!==before)return notice("Правила изменились, повторите импорт.",true);
      apply(b);notice("Добавлено правил · "+rules.length+". Проверьте порядок и нажмите «Сохранить».");
    }catch(err){notice(String(err),true)}
  }
  e("append").onclick=()=>accept(true);e("import-add").onclick=()=>accept(false);
  window.routingPage=tab=>{
    if(tab==="services")cards();
    if(tab==="feeds"&&!updating)api("feeds").then(r=>{if(!updating)renderFeeds(r)}).catch(err=>notice(String(err),true));
    if(tab==="import")preview();
  };
})();
