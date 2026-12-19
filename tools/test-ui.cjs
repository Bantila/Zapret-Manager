const {chromium}=require("../.local/node_modules/playwright-core");
const {pathToFileURL}=require("node:url");
const assert=require("node:assert/strict");
(async()=>{
const browser=await chromium.launch({executablePath:process.env.CHROME_PATH||"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",headless:true});
try {
 const p=await browser.newPage({viewport:{width:1100,height:760}});
 p.setDefaultTimeout(3000);
 const errors=[];
 p.on("pageerror",e=>{errors.push(String(e));console.error(e)});
 await p.addInitScript(()=>{
   Object.defineProperty(navigator,"clipboard",{value:{readText:async()=>"Demo"}});
   let active=null,book=null;
   window.__TAURI__={core:{invoke:async(cmd,{request:r}={})=>{
     if(cmd==="snapshot")return {names:[],task:"update",version:"2.0.0",logs:[],serial:0,done:0,total:0,admin:true};
     if(cmd==="proxy_command")return {sources:[],active:null};
     if(cmd==="focus_editor")return;
     if(cmd!=="route_command")throw Error(cmd);
     switch(r.action){
       case "load":return {active,book,revision:"33",strategies:["General","ALT"],geosite:["category-ru","tld-ru","category-ai-!cn","category-games","category-dev","category-bank-ru","category-gov-ru","category-ads-and-telemetry","youtube","discord","openai","telegram","spotify","steam","twitch","github","google","netflix","riot","category-games","twitter","whatsapp"],geoip:["telegram"],nodes:[{name:"Франкфурт",source:"Моя подписка",key:"k1",protocol:"VLESS",core:"Xray",transport:"XHTTP",host:"example.org",port:443}]};

       case "feeds":case "save_feeds":case "update_feeds":return {state:{selected:r.selection||["xtls"],auto:true,attempt:Date.now()/1000,packs:{}},sources:[["xtls","XTLS/Xray-rules-dat"],["ru","Runet Freedom"],["vernette","vernette/rulesets"]]};
       case "throne":return [{id:1,name:"Bypass Russia",fallback:"proxy",warnings:["№1 — действие hijack-dns"],rules:[{name:"Россия",kind:"geosite",values:"category-ru",enabled:true,app:"",network:"",ports:"",target:"direct"}]}];
       case "browse_exe":return ["D:\\Games\\other.exe"];
       case "apps":return ["D:\\Games\\game.exe"];
       case "network":return {conflicts:["throne-tun"]};
       case "test":return {name:"youtube",target:"k1"};
       case "verify":return {cores:2,warnings:[]};
       case "save":book=structuredClone(r.book);return "34";
       case "start":return active={profile:book.profiles[0].name,tun:false,port:10809,warnings:[],events:[[1790000000,"example.org → k1"]]};
       case "status":return active;
       case "stop":return active=null;
       default:throw Error(r.action);
     }
   }}}
 });
 await p.goto(pathToFileURL(process.cwd()+"/ui/index.html").href);
 const shot=async n=>{await p.waitForTimeout(210);await p.screenshot({path:".local/rt-"+n+".png"})};
 const click=s=>p.locator(s).first().click();
 await click('nav [data-page="proxy"]');
 for(const [field,text] of [["#px-input","https://example.org/demo"],["#px-name","Some label"]]){
    await click(field);await p.keyboard.type(text,{delay:25});assert.equal(await p.inputValue(field),text);
    await p.locator(field).selectText();
    await click(field==="#px-input"?"#px-paste":"#px-paste-name");
    assert.equal(await p.inputValue(field),"Demo");
 }
 await click('nav [data-page="routing"]');
 await click("#rt-mode");await click("#pick-items button:has-text('SOCKS5')");assert.equal(await p.inputValue("#rt-mode"),"local");
 await click("#rt-mode");await click("#pick-items button:has-text('TUN')");
 await click('[data-category="ru"]');assert.equal(await p.inputValue("#rt-target"),"direct");await click("#rt-close");
 await click('[data-category="ai"]');await click("#rt-target");await click("#pick-items button:has-text('Франкфурт')");assert.equal(await p.inputValue("#rt-target"),"k1");await click("#rt-close");
 await click('[data-rt="feeds"]');await click("#rt-sources input");await click("#rt-download");await shot("feeds");
 await click('[data-rt="import"]');await click("#rt-throne");await click("#rt-mapping select");await click("#pick-items button:has-text('Франкфурт')");await shot("throne");await click("#rt-import-add");
 await p.selectOption("#rt-profile","0");
 await click('[data-preset="games"]');await click('#rt-choices button');await click("#rt-exe");assert.match(await p.inputValue("#rt-values"),/other.exe/);await click('#rt-accept');
 await click('[data-preset="sites"]');await shot("services");await click('.rt-card:has-text("YouTube") strong:text-is("YouTube")');await p.fill("#rt-find-node","vless");await click("#rt-node-list button");
 await shot("editor");await click("#rt-accept");await click("#rt-save");await shot("rules");
 assert.equal(await p.locator(".rt-rule").count(),4);
 await click(".rt-rule:last-child .rt-shift");
 assert.match(await p.innerText(".rt-rule:nth-child(3)"),/Франкфурт/);
 await click("#rt-options");await click("#rt-copy-profile");assert.equal(await p.locator("#rt-profile option").count(),3);
 await p.selectOption("#rt-profile","0");
 await click("[data-rt=test]");await p.fill("#rt-q-host","youtube.com");await click("#rt-test button");assert.match(await p.innerText("#rt-result"),/Франкфурт/);
 await click("[data-rt=rules]");await click("#theme");await p.setViewportSize({width:840,height:620});await shot("small");
 for(const w of [840,926,970,1100,1121,1200]){
   await p.setViewportSize({width:w,height:720});
   assert.deepEqual(await p.evaluate(()=>Array.from(document.querySelectorAll("main,.top,.rt-rule,#rt-workspace")).filter(x=>x.scrollWidth>x.clientWidth+1).map(x=>[x.className,x.scrollWidth,x.clientWidth])),[]);
 }
 await click("#rt-verify");assert.match(await p.innerText("#rt-message"),/Проверены/);
 await p.selectOption("#rt-mode","local");await click("#rt-power");await click("#ok");await click("[data-rt=events]");assert.match(await p.innerText("#rt-events"),/Франкфурт/);await click("#rt-power");
 assert.deepEqual(errors,[]);console.log("PASS");
}finally{await browser.close()}
})().catch(e=>{console.error(e);process.exit(1)});
