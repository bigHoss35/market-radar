"use strict";
const $ = id => document.getElementById(id);
const token = document.querySelector('meta[name="radar-token"]').content;
const money = n => n == null || !Number.isFinite(Number(n)) ? "—" : Number(n).toLocaleString("en-US", {style:"currency",currency:"USD"});
const num = (n, d=2) => n == null || !Number.isFinite(Number(n)) ? "—" : Number(n).toLocaleString("en-US", {maximumFractionDigits:d});
const pct = n => n == null ? "—" : (n > 0 ? "+" : "") + num(n) + "%";
let displayTimezone="America/New_York",refreshMilliseconds=60000,largeMoveThreshold=10,displayItemLimit=25;
const date = t => !t ? "Unavailable" : /^\d{4}-\d{2}-\d{2}$/.test(t) ? t : new Date(t).toLocaleString("en-US", {timeZone:displayTimezone, month:"short",day:"numeric",hour:"numeric",minute:"2-digit",second:"2-digit",timeZoneName:"short"});
let connected=false, scan=null, selected=null, busy=false, timer=null, orderBusy=false,configLoaded=false;
function el(tag, text, cls) {
  const n=document.createElement(tag); if(text!=null)n.textContent=String(text); if(cls)n.className=cls; return n;
}
function replace(node, children) { node.replaceChildren(...children); }
function notice(text,good=false) { const n=$("notice"); n.hidden=!text; n.textContent=text||""; n.classList.toggle("good",good); }
async function api(path, body) {
  const opt={headers:{"X-Radar-Token":token}};
  if(body!==undefined){opt.method="POST";opt.headers["Content-Type"]="application/json";opt.body=JSON.stringify(body);}
  const res=await fetch("/api/"+path,opt);
  const data=await res.json();
  if(!res.ok)throw new Error(data.error||"Request failed");
  return data;
}
function status(value,feed) {
  connected=value;
  $("mode").textContent=value?"PAPER CONNECTED · "+feed.toUpperCase():"DEMO · fictional data";
  $("mode").classList.toggle("connected",value);
  $("connectToggle").textContent=value?"Disconnect paper":"Connect Alpaca paper";
  $("scanHint").textContent=value?"The scan uses the selected market feed. Discovery priority is not a buy recommendation.":"Demo mode uses invented tickers. Connect paper credentials for market data.";
  $("submitOrder").disabled=!value;
  $("autoScan").disabled=!value;
  if(!value){$("autoScan").checked=false; clearInterval(timer);}
}
function applyState(state){
  displayTimezone=state.ui.timezone;
  refreshMilliseconds=state.ui.refresh_seconds*1000;
  displayItemLimit=state.ui.display_item_limit;
  largeMoveThreshold=state.large_move_threshold;
  $("autoScanLabel").textContent="Refresh every "+state.ui.refresh_seconds+"s";
  $("metricMoveLabel").textContent="Moves ≥ "+num(largeMoveThreshold)+"%";
  $("movers").checked=state.include_movers;
  const labels={iex:"IEX · limited",sip:"SIP · entitlement required",delayed_sip:"Delayed SIP · no buys"};
  const current=$("feed").value;
  replace($("feed"),state.feeds.map(value=>{const option=el("option",labels[value]||value);option.value=value;return option;}));
  $("feed").value=state.feeds.includes(current)?current:state.feed;
  const risk=state.paper_risk;
  $("paperRiskHint").textContent="Buy safeguards: "+money(risk.max_ticket_usd)+"/order, "+money(risk.max_symbol_exposure_usd)+"/symbol, "+money(risk.max_total_exposure_usd)+" total exposure, fresh quote, at least "+money(risk.minimum_price_usd)+" price, spread ≤ "+num(risk.maximum_spread_percent)+"%. No margin or shorting. These are test limits, not investment recommendations.";
  if(timer&&$("autoScan").checked&&connected){clearInterval(timer);timer=setInterval(runScan,refreshMilliseconds);}
}
function chartRow(label,value) {
  const n=el("div",null,"detail-meta"); n.append(el("span",label),el("strong",value));return n;
}
function safeLink(raw) {
  try { const u=new URL(raw); if(u.protocol==="https:"||u.protocol==="http:")return u.href; }catch{}
  return null;
}
function renderDetail() {
  const row=scan?.rows.find(r=>r.symbol===selected);
  if(!row){replace($("detail"),[el("p","Select a symbol to inspect timestamps, news and risk flags.","muted")]); return;}
  const items=[el("div",row.symbol,"detail-title"),el("p",row.source+" · "+row.feed,"muted"),
    chartRow("Last price",money(row.price)),chartRow("Day move",pct(row.change)),
    chartRow("Reported trade",date(row.trade_at)),chartRow("Quote",date(row.quote_at)),
    chartRow("Bid / ask",money(row.bid)+" / "+money(row.ask)),
    chartRow("Quoted spread",row.spread==null?"—":num(row.spread)+"%"),
    chartRow("Today's volume",num(row.volume,0)),chartRow("Prior full-session volume",num(row.prior_volume,0)),
    el("h3","Why flagged")];
  if(row.reasons.length){const ul=el("ul"); for(const reason of row.reasons)ul.append(el("li",reason));items.push(ul);}else items.push(el("p","No rule matched.","muted"));
  if(row.flags.length){items.push(el("h3","Risk flags")); const ul=el("ul",null,"warning");row.flags.forEach(v=>ul.append(el("li",v)));items.push(ul);}
  if(row.tags.length){const tags=el("div"); row.tags.forEach(v=>tags.append(el("span",v,"chip")));items.push(tags);}
  items.push(el("h3","Recent headlines"));
  if(!row.articles.length)items.push(el("p","No matching articles were returned.","muted"));
  for(const article of row.articles){
    const block=el("div",null,"news");
    const url=safeLink(article.url);let title;
    if(url){title=el("a",article.headline);title.href=url;title.target="_blank";title.rel="noopener noreferrer";}
    else title=el("strong",article.headline);
    block.append(title,el("small",(article.source||"Unknown source")+" · "+date(article.created_at)));items.push(block);
  }
  const note=el("button","Add research note","secondary");note.onclick=()=>{$("noteSymbol").value=row.symbol;tab("journal");$("note").focus();};
  items.push(note);
  if(connected&&scan.mode!=="demo"){
    const paper=el("button","Open paper ticket","secondary"); paper.onclick=()=>{$("orderSymbol").value=row.symbol;$("limit").value=row.ask?Number(row.ask).toFixed(2):"";estimate();tab("paper");};items.push(paper);
  }
  replace($("detail"),items);
}
function renderRows(){
  const shown=(scan?.rows||[]).filter(r=>r.symbol.includes($("filter").value.trim().toUpperCase()));
  const rows=[];
  for(const row of shown){
    const tr=el("tr"); if(row.symbol===selected)tr.classList.add("selected");
    tr.tabIndex=0;tr.setAttribute("aria-label","Inspect "+row.symbol);
    const activate=()=>{selected=row.symbol;renderRows();renderDetail();};
    tr.onclick=activate;tr.onkeydown=e=>{if(e.key==="Enter"||e.key===" "){e.preventDefault();activate();}};
    const score=el("td");score.append(el("strong",row.score+"/100"));
    tr.append(el("td",row.symbol),el("td",money(row.price)),el("td",pct(row.change),row.change>=0?"pos":"neg"),el("td",row.volume_fraction==null?"—":num(row.volume_fraction)+"×"),score);rows.push(tr);
  }
  if(!rows.length){const tr=el("tr");const td=el("td","No matching symbols");td.colSpan=5;tr.append(td);rows.push(tr);}
  replace($("rows"),rows);
}
function renderScan(data) {
  scan=data;
  const scanLargeMove=data.scoring_config?.large_move_threshold_percent??largeMoveThreshold;
  if(!data.rows.some(r=>r.symbol===selected))selected=data.rows[0]?.symbol||null;
  $("metricSymbols").textContent=data.rows.length;
  $("metricMoveLabel").textContent="Moves ≥ "+num(scanLargeMove)+"%";
  $("metricMoves").textContent=data.rows.filter(r=>r.change!=null&&Math.abs(r.change)>=scanLargeMove).length;
  $("metricNews").textContent=data.rows.filter(r=>r.articles.length).length;
  $("metricTime").textContent=date(data.at);
  $("metricFeed").textContent=data.feed+(data.mode==="demo"?" · fictional":" · Alpaca");
  renderRows();renderDetail();
  notice(data.warnings.join("\n"),false);
}
async function runScan(){
  if(busy)return;busy=true;$("scanBtn").disabled=true;$("scanBtn").textContent="Scanning…";
  try{renderScan(await api("scan",{watchlist:$("watchlist").value,movers:$("movers").checked}));}
  catch(e){notice(e.message);}
  finally{busy=false;$("scanBtn").disabled=false;$("scanBtn").textContent="Scan market";}
}
async function portfolio(){
  $("refreshPortfolio").disabled=true;
  try{
    const data=await api("portfolio");
    if(!data.connected){replace($("accountSummary"),[el("p","Connect Alpaca paper to view the simulation account.","muted")]);replace($("positions"),[]);replace($("orders"),[]);return;}
    replace($("accountSummary"),["cash","equity"].map(k=>{const n=el("div",null,"metric");n.append(el("span",k==="cash"?"Paper cash":"Paper equity"),el("strong",money(data.account[k])));return n;}));
    replace($("positions"),data.positions.map(p=>{const n=el("tr");n.append(el("td",p.symbol),el("td",num(p.qty,6)),el("td",money(p.market_value)),el("td",money(p.unrealized_pl),Number(p.unrealized_pl)>=0?"pos":"neg"));return n;}));
    replace($("orders"),data.orders.map(o=>{const n=el("tr");n.append(el("td",o.symbol),el("td",o.side),el("td",num(o.qty,6)),el("td",money(o.limit_price)),el("td",o.status));return n;}));
  }catch(e){notice(e.message);}finally{$("refreshPortfolio").disabled=false;}
}
async function journal(){
  try{
    const entries=await api("history");
    replace($("history"),entries.length?entries.map(item=>{
      const n=el("article",null,"note"),p=item.payload,header=el("strong",item.kind.replaceAll("_"," ").toUpperCase()+" · "+date(item.at));n.append(header);
      if(item.kind==="scan"){
        n.append(el("p",p.rows.length+" snapshots · "+p.feed+" · "+p.rows.slice(0,5).map(r=>r.symbol+" "+r.score).join(", ")));
        const inspect=el("button","Inspect saved scan","secondary");inspect.onclick=()=>{tab("radar");renderScan(p);notice("Historical snapshot from "+date(p.at)+". Not a current quote.");};n.append(inspect);
      }else if(item.kind==="sec_lookup"){n.append(el("p",p.company+" · "+p.filings.length+" filings · "+p.financials.length+" annual facts"));const inspect=el("button","Inspect saved SEC records","secondary");inspect.onclick=()=>{tab("filings");renderSEC(p);notice("Historical lookup from "+date(p.at));};n.append(inspect);}
      else if(item.kind==="research_note"){n.append(el("p",(p.symbol?p.symbol+" — ":"")+p.note));}
      else n.append(el("p",JSON.stringify(p,null,2)));
      return n;
    }):[el("p","New scans, research notes and paper order receipts will appear here.","muted")]);
  }catch(e){notice(e.message);}
}
async function replay(){
  const raw=$("replayAt").value;
  let query="";
  if(raw){
    const cutoff=new Date(raw);
    if(!Number.isFinite(cutoff.getTime())){notice("Enter a valid replay time.");return;}
    query="?as_of="+encodeURIComponent(cutoff.toISOString());
  }
  try{
    const data=await api("replay"+query);
    $("replaySummary").textContent="Known by "+date(data.as_of)+": "+data.observation_count+" source observations and "+data.claim_count+" derived claims.";
    const items=[el("h3","Latest source observations")];
    if(!data.observations.length)items.push(el("p","No source evidence was known by this time.","muted"));
    for(const item of data.observations.slice(0,displayItemLimit)){
      const block=el("div",null,"news");
      const title=(item.symbol?item.symbol+" · ":"")+item.kind.replaceAll("_"," ");
      block.append(external(item.source_url,title),el("small",item.source+" · first seen "+date(item.first_seen_at)));
      if(item.published_at)block.append(el("small","Published: "+date(item.published_at)));
      else if(item.occurred_at)block.append(el("small","Occurred: "+date(item.occurred_at)));
      items.push(block);
    }
    items.push(el("h3","Latest derived claims"));
    if(!data.claims.length)items.push(el("p","No derived claims were computed by this time.","muted"));
    for(const item of data.claims.slice(0,displayItemLimit)){
      const block=el("div",null,"news");
      const score=item.payload.score==null?"": " · priority "+item.payload.score+"/100";
      block.append(el("strong",(item.symbol||item.subject_id)+score),el("small",item.method+" · computed "+date(item.computed_at)));
      if(item.payload.reasons?.length)block.append(el("small",item.payload.reasons.join("; ")));
      items.push(block);
    }
    replace($("replayResults"),items);
  }catch(e){notice(e.message);}
}
async function configuration(){
  try{
    const data=await api("config");
    replace($("configInvariants"),Object.entries(data.invariants).map(([key,value])=>{const n=el("div",null,"invariant");n.append(el("strong",key.replaceAll("_"," ")),el("span",value));return n;}));
    const editors=[];
    for(const [section,values] of Object.entries(data.sections)){
      const panel=el("section",null,"panel settings-editor");
      const heading=el("div",null,"panel-heading"),title=el("div");title.append(el("h2",section.replaceAll("_"," ")),el("small",section+".yaml"));
      const save=el("button","Save","secondary"),textarea=el("textarea");textarea.spellcheck=false;textarea.value=JSON.stringify(values,null,2);
      save.onclick=async()=>{
        let parsed;
        try{parsed=JSON.parse(textarea.value);}catch{notice(section+" contains invalid JSON-compatible YAML.");return;}
        save.disabled=true;
        try{
          const result=await api("config",{section,values:parsed});
          textarea.value=JSON.stringify(result.values,null,2);
          const state=await api("state");applyState(state);if(section==="scanner")$("watchlist").value=state.watchlist;
          notice(section+" configuration saved."+(result.restart_required?" Restart Market Radar for server-setting changes.":""),true);
        }catch(e){notice(e.message);}finally{save.disabled=false;}
      };
      heading.append(title,save);panel.append(heading,textarea);editors.push(panel);
    }
    replace($("configEditors"),editors);configLoaded=true;
  }catch(e){notice(e.message);}
}
function tab(id) {
  document.querySelectorAll(".view").forEach(n=>n.classList.toggle("hidden",n.id!==id));
  document.querySelectorAll(".tab").forEach(n=>n.classList.toggle("active",n.dataset.tab===id));
  if(id==="paper")portfolio(); if(id==="journal"){journal();replay();} if(id==="settings"&&!configLoaded)configuration();
}
function estimate(){const q=Number($("qty").value),p=Number($("limit").value);$("estimate").textContent="Maximum notional: "+(q>0&&p>0?money(q*p):"—");}
document.querySelectorAll(".tab").forEach(n=>n.onclick=()=>tab(n.dataset.tab));
$("scanBtn").onclick=runScan;
$("filter").oninput=renderRows;
$("autoScan").onchange=()=>{clearInterval(timer);if($("autoScan").checked&&connected){timer=setInterval(runScan,refreshMilliseconds);runScan();}};
$("connectToggle").onclick=async()=>{
  if(connected){
    try{await api("disconnect",{});status(false,"");await runScan();notice("Disconnected. No new paper orders can be submitted.",true);}catch(e){notice(e.message);}
  }else $("connectPanel").classList.toggle("hidden");
};
$("connectForm").onsubmit=async e=>{
  e.preventDefault();const key=$("key").value,secret=$("secret").value,feed=$("feed").value;
  $("key").value="";$("secret").value="";
  const btn=e.target.querySelector("button");btn.disabled=true;
  try{const r=await api("connect",{key,secret,feed});status(true,r.feed);$("connectPanel").classList.add("hidden");await runScan();}
  catch(e){notice(e.message);}finally{btn.disabled=false;}
};
$("refreshPortfolio").onclick=portfolio;
$("refreshJournal").onclick=journal;
$("refreshConfig").onclick=configuration;
$("replayForm").onsubmit=e=>{e.preventDefault();replay();};
$("qty").oninput=estimate;$("limit").oninput=estimate;
$("orderForm").onsubmit=async e=>{
  e.preventDefault(); if(orderBusy)return;
  const side=$("side").value,symbol=$("orderSymbol").value.trim().toUpperCase(),qty=$("qty").value,limit=$("limit").value,confirm=$("confirm").value;
  if(confirm!=="PAPER"){notice("Type PAPER exactly to approve a paper order.");return;}
  if(!window.confirm("Submit a simulated "+side+" limit order for "+qty+" shares of "+symbol+" at "+money(limit)+"? No real money."))return;
  orderBusy=true;$("submitOrder").disabled=true;$("confirm").value="";
  try{const r=await api("order",{symbol,side,qty,limit,confirm,client_id:crypto.randomUUID()});notice("Paper broker returned: "+r.status+" — order "+r.id,true);await portfolio();}
  catch(e){notice(e.message);}finally{orderBusy=false;$("submitOrder").disabled=!connected;}
};
$("noteForm").onsubmit=async e=>{e.preventDefault();try{await api("note",{symbol:$("noteSymbol").value,note:$("note").value});$("note").value="";notice("Research note saved.",true);await journal();}catch(e){notice(e.message);}};
(async()=>{try{const state=await api("state");applyState(state);status(state.connected,state.feed);$("watchlist").value=state.watchlist;await runScan();}catch(e){notice(e.message);}})();

function external(url,label) {
  const href=safeLink(url); if(!href)return el("span",label);
  const a=el("a",label);a.href=href;a.target="_blank";a.rel="noopener noreferrer";return a;
}
function renderSEC(data) {
  const filings=el("section",null,"panel"),facts=el("section",null,"panel");
  filings.append(el("h2",data.company+" · "+data.symbol),el("p","CIK "+data.cik+" · SEC records retrieved "+date(data.at),"muted"),el("h3","Recent material and periodic filing types"));
  if(!data.filings.length)filings.append(el("p","No matching filing types returned.","muted"));
  for(const f of data.filings){
    const item=el("div",null,"news");item.append(external(f.url,f.form+" — "+f.filed),el("small","Accepted: "+(f.accepted_at||"Not available")+" · "+(f.accession||"No accession")));
    if(f.items)item.append(el("small","Reported 8-K items: "+f.items));
    filings.append(item);
  }
  facts.append(el("h2","Reported annual financial facts"),el("p","USD · latest period available per metric; source tags and dates shown.","muted"));
  if(!data.financials.length)facts.append(el("p","No supported US GAAP annual metrics returned.","muted"));
  for(const f of data.financials){
    const item=el("div",null,"news");item.append(el("strong",f.label+" · "+money(f.value)),el("small","Period "+(f.start||"as of")+" – "+f.end+" · filed "+f.filed),external(f.url,f.tag));facts.append(item);
  }
  replace($("secResults"),[filings,facts]);
  notice(data.warnings.join("\n"));
}
$("secForm").onsubmit=async e=>{
  e.preventDefault();const btn=e.target.querySelector("button");btn.disabled=true;btn.textContent="Fetching…";
  try{const data=await api("sec",{symbol:$("secSymbol").value,contact:$("secContact").value});renderSEC(data);}
  catch(e){notice(e.message);}finally{btn.disabled=false;btn.textContent="Find SEC records";}
};
