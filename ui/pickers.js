"use strict";
(() => {
  // Native select popups can lose focus in WebView2. Keep the actual form
  // controls, but render the choices inside the webview, including in dialogs.
  const box=$("#pick"), field=$("#pick-find"), list=$("#pick-items");
  let source;
  const label=s=>s.getAttribute("aria-label") || s.labels?.[0]?.firstChild?.textContent?.trim() || "Выберите вариант";
  function show(){
    const term=field.value.trim().toLowerCase();
    const rows=[];
    for(const o of source.options){
      if(o.hidden || !o.text.toLowerCase().includes(term))continue;
      const b=document.createElement("button");
      b.type="button";b.textContent=o.text;b.disabled=o.disabled;
      b.setAttribute("aria-pressed",String(o.selected));
      b.onclick=()=>{
        const s=source;
        box.close();
        s.value=o.value;
        s.dispatchEvent(new Event("input",{bubbles:true}));
        s.dispatchEvent(new Event("change",{bubbles:true}));
        s.focus({preventScroll:true});
      };
      rows.push(b);
    }
    list.replaceChildren(...rows);
    if(!rows.length)list.textContent="Нет совпадений";
    list.scrollTop=0;
  }
  function open(s){
    if(box.open || s.disabled)return;
    source=s;
    $("#pick-title").textContent=label(s);
    field.hidden=s.options.length<6;
    field.value="";
    show();box.showModal();
    const current=list.querySelector('[aria-pressed="true"]');
    (field.hidden ? current || $("#pick-close") : field).focus();
    current?.scrollIntoView({block:"nearest"});
  }
  field.oninput=show;
  $("#pick-close").onclick=()=>box.close();
  box.onkeydown=ev=>{
    if(ev.key==="Enter"&&ev.target===field){ev.preventDefault();list.querySelector("button:enabled")?.click()}
    if(ev.key==="ArrowDown"||ev.key==="ArrowUp"){
      ev.preventDefault();
      const items=Array.from(list.querySelectorAll("button:enabled"));
      const i=items.indexOf(ev.target);
      items[Math.max(0,Math.min(items.length-1,i+(ev.key==="ArrowDown"?1:-1)))]?.focus();
    }
  };
  document.addEventListener("mousedown",ev=>{
    if(ev.button!==0)return;
    if(ev.target instanceof HTMLSelectElement){ev.preventDefault();open(ev.target)}
  },true);
  // Only a user click may request native focus. A focusin listener here
  // would continually move focus between WebView2's child windows.
  document.addEventListener("pointerdown",ev=>{
    if(ev.isTrusted && ev.button===0 && ev.target.matches?.("input,textarea,[contenteditable]") && !document.hasFocus() && invoke){
      invoke("focus_editor").catch(()=>{});
    }
  },true);
  document.addEventListener("keydown",ev=>{
    if(ev.target instanceof HTMLSelectElement && ["Enter"," ","F4","ArrowDown","ArrowUp"].includes(ev.key)){
      ev.preventDefault();open(ev.target);
    }
  },true);
  document.addEventListener("click",ev=>{
    if(ev.target instanceof HTMLSelectElement && !ev.detail){ev.preventDefault();open(ev.target)}
  });
})();
