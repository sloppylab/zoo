/* papers.js: the Papers tab (#/papers) and one page per paper (#/paper/<arxiv id>).
   Data: GET /api/papers (list with citation signals), /api/paper?id= (refs, cited by, links), /api/paper-pdf?id= (library PDF).
   Signals: total citations and per year (OpenAlex), FWCI (field-normalised, 1 = field average), builder citations (cited by a model
   tech report in the registry), models / datasets that come from the paper. Raw totals favour old and survey papers, so "now"
   (citations this year) is the default sort. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
/* the list is ranked, filtered and paged on the server (py/papers_api.py list_page): one page of rows + the funnel counts */
function list(o){var u='api/papers?'+Object.keys(o).filter(function(k){return o[k]}).map(function(k){return k+'='+encodeURIComponent(o[k])}).join('&');return fetch(u).then(function(r){if(!r.ok)throw new Error('api/papers '+r.status);return r.json()})}
function lib(){return fetch('api/paper-library').then(function(r){return r.ok?r.json():{have:{},quality:{}}}).catch(function(){return {have:{},quality:{}}})}
var AXQ=/^(\d{4}\.\d{4,5}|[a-z\-]+(\.[A-Z]{2})?\/\d{7})(v\d+)?$/i;
var HAVE=[['linked','Linked to the registry'],['f','Downloaded'],['p','Parsed'],['l','Labelled']];
var ICON={  /* 14px line icons, currentColor, with a tooltip; one per library stage */
  f:['M8 2v8m-3.5-3L8 10.5 11.5 7M3 13h10','downloaded: LaTeX source / PDF in the library'],
  p:['M4 2h5l3 3v9H4zM9 2v3h3M6 8h4M6 10.5h4','parsed: sections, tables, roles'],
  l:['M2.5 8.5 8 3h5v5l-5.5 5.5zM10.5 5.5h.01','labelled: ideas and claims extracted'],
  r:['M6.5 9.5l3-3M7 4.5l1-1a2.5 2.5 0 0 1 3.5 3.5l-1 1M9 11.5l-1 1A2.5 2.5 0 0 1 4.5 9l1-1','in the registry: tied to a model, dataset or benchmark']};
function ico(k,on){var x=ICON[k];return '<span title="'+x[1]+'" style="display:inline-flex;vertical-align:-2px;margin-right:3px;color:'+(on?'var(--c1)':'var(--line)')+'"><svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-label="'+x[1]+'">'+'<path d="'+x[0]+'"/></svg></span>'}
Z.ico=ico;
function badges(h,reg){h=h||{};if(!h.f&&!h.p&&!h.l&&!reg)return '';return '<span style="white-space:nowrap">'+ico('f',h.f||h.p)+ico('p',h.p)+ico('l',h.l)+(reg?ico('r',1):'')+'</span>'}
var NOW=new Date(),CY=NOW.getFullYear(),FRAC=Math.max(0.05,(NOW-new Date(CY,0,1))/(365.25*864e5));   /* share of the current year elapsed */
var KINDS=[['research','Research'],['model report','Model reports'],['benchmark','Benchmarks'],['dataset','Datasets'],['survey','Surveys']];
var SORTS=[['now','Cited in window'],['rising','Rising'],['young','Young and fast'],['builder','Cited by model reports'],['total','Total citations'],['fwci','Field-normalised (FWCI)'],['new','Newest']];
function n(x){return x==null?'':Z.fmt&&Z.fmt.int?Z.fmt.int(x):Number(x).toLocaleString('en-US')}
function cy(p){return (p.by&&p.by[CY])||0}
function prev(p){return (p.by&&p.by[CY-1])||0}
/* OpenAlex counts are per calendar year; a rolling window spreads each year evenly over its months (the current year over the months elapsed). */
var CM=FRAC*12;
function win(p,from,to){   /* citations received between `from` and `to` months ago (0 = now) */
  var s=0,by=p.by||{};
  for(var y=CY;y>=CY-4;y--){var len=y===CY?CM:12,end=y===CY?0:CM+(CY-1-y)*12,start=end+len;
    var lo=Math.max(from,end),hi=Math.min(to,start);if(hi>lo)s+=(by[y]||0)*(hi-lo)/len}
  return s}
function last(p,m){return win(p,0,m)}
function growth(p){var a=win(p,12,24),b=win(p,0,12);return a>=20?b/a:(b>=50?9:0)}   /* last 12 months / the 12 before */
function age(p){return p.y?Math.max(3,(CY-p.y)*12+CM-6):null}   /* months since publication, assuming mid-year */
function rate(p){var a=age(p);return a&&p.c!=null?p.c/a:0}
function spark(by,y0){
  var ys=[];for(var y=Math.max(y0||2015,CY-9);y<=CY;y++)ys.push(y);
  var v=ys.map(function(y){var x=(by&&by[y])||0;return y===CY?x/FRAC:x}),mx=Math.max.apply(null,v);if(!mx)return '';
  var W=80,H=18,bw=W/ys.length;
  return '<svg width="'+W+'" height="'+H+'" viewBox="0 0 '+W+' '+H+'" aria-hidden="true">'+v.map(function(x,i){var h=(H-1)*x/mx;return '<rect x="'+(i*bw+0.5).toFixed(1)+'" y="'+(H-h).toFixed(1)+'" width="'+Math.max(1,bw-1).toFixed(1)+'" height="'+h.toFixed(1)+'" fill="var(--c1)"'+(ys[i]===CY?' opacity=".5"':'')+'/>'}).join('')+'</svg>'}
function kindLab(k){var r=KINDS.filter(function(x){return x[0]===k})[0];return r?r[1].replace(/s$/,''):k}
function plink(p){return p.ax?'<a href="'+esc(Z.link('paper',p.ax))+'">'+esc(p.t||p.ax)+'</a>':esc(p.t||'')}

function index(el,P){
  P=P||{};var kind=P.k||'',sort=P.sort||'now',W=P.w==='12'?12:24,q=(P.q||'').trim().toLowerCase(),lim=+P.n||100,hv=P.have||'';
  el.innerHTML='<section class="panel detail"><div class="empty">Loading papers…</div></section>';
  var isAx=q&&AXQ.test(q),qax=isAx?q.replace(/v\d+$/,''):'';
  return Promise.all([list({k:kind,w:W===12?'12':'',sort:sort,have:hv,ax:qax,n:lim}),lib()]).then(function(X){
    var D=X[0],L=X[1];
    var R=D.papers;
    function link(o){var p={k:kind,sort:sort,w:W===12?'12':'',q:P.q||'',have:hv};for(var k in o)p[k]=o[k];for(var k2 in p)if(!p[k2]||(k2==='sort'&&p[k2]==='now'))delete p[k2];return Z.link('papers','',p)}
    function chip(on,href,t){return '<a class="chip" href="'+esc(href)+'" aria-pressed="'+on+'" style="text-decoration:none">'+t+'</a>'}
    var cnt=D.kinds||{},hc=D.have||{};
    var Q=L.quality||{};
    var h='<div class="dh"><div><h2>Papers <small style="font-weight:400;color:var(--mute)">which papers the field builds on, and when</small></h2><div class="sub"><span>'+D.tech_reports+' model tech reports as "builders"</span></div></div></div>';
    var tiles=[['Indexed',D.indexed,link({have:'',q:'',n:''}),'arXiv CS + stat.ML: title and abstract (Kaggle dump), searchable'],['With citation counts',D.with_counts,link({have:'',q:'',sort:'total',n:''}),'OpenAlex counts fetched']]
      .concat(HAVE.map(function(x){return [ico(x[0]==='linked'?'r':x[0],1)+x[1],hc[x[0]],link({have:x[0],q:'',n:'',sort:'new'}),{linked:'tied to a model, dataset or benchmark in zoo',f:'LaTeX source and/or PDF in library/',p:'LaTeX parsed: sections, tables, roles (parser latex-4)',l:'paragraphs labelled with ideas and claims by the LLM (v3)'}[x[0]]]}));
    h+='<section class="panel" style="margin-top:10px"><h3 class="h3">Library <small>how far each paper got; click a number to list those papers</small></h3><div style="display:flex;gap:6px;flex-wrap:wrap;align-items:stretch">'+tiles.map(function(t,i){var on=(i>1&&hv===HAVE[i-2][0]);return (i>1?'<span style="align-self:center;color:var(--mute)">›</span>':'')+'<a href="'+esc(t[2])+'" title="'+esc(t[3])+'" style="text-decoration:none;color:inherit;padding:6px 10px;border:1px solid '+(on?'var(--c1)':'var(--line)')+';border-radius:8px;min-width:96px"><div style="font-size:12px;color:var(--mute)">'+t[0]+'</div><div style="font-size:20px;font-weight:600">'+n(t[1])+'</div></a>'}).join('')+'</div>'+
      (Q.parsed?'<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">Parse quality over '+n(Q.parsed)+' parsed papers (structure, not hand-checked): median '+n(Q.chunks_median)+' chunks and '+n(Q.tables_median)+' tables per paper; '+n(Q.no_tables)+' with no table; chunks with no section role ("other"): median '+Math.round((Q.other_role_median||0)*100)+'%, '+n(Q.mostly_other)+' papers mostly "other". '+
      'LaTeX source is parsed (PDF-only papers use a fallback without table structure); figures keep only captions. '+n(Q.chunks_in_db)+' parsed papers are loaded into the DB for full-text search inside the body. Measured quality per stage (model-audited): <a href="'+esc(Z.link('pipeline'))+'">pipeline</a>, <a href="'+esc(Z.link('stage','parse'))+'">parse</a>, <a href="'+esc(Z.link('stage','label'))+'">label</a>.</p>':'')+'</section>';
    h+='<section class="panel" style="margin-top:10px;display:flex;flex-direction:column;gap:8px">'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Kind</b>'+chip(!kind,link({k:'',n:''}),'All')+KINDS.map(function(k){return chip(kind===k[0],link({k:k[0],n:''}),k[1]+' <small>'+n(cnt[k[0]]||0)+'</small>')}).join('')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Window</b>'+chip(W===24,link({w:'',n:''}),'Last 24 months')+chip(W===12,link({w:'12',n:''}),'Last 12 months')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Sort</b>'+SORTS.map(function(s){return chip(sort===s[0],link({sort:s[0],n:''}),s[1])}).join('')+'</div>'+
      '<form class="chips" id="pq"><b style="font-size:12px;align-self:center;width:60px">Find</b><input name="q" value="'+esc(P.q||'')+'" placeholder="words in title or abstract, or an arXiv id" style="font:inherit;font-size:13px;padding:3px 8px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink);width:280px"></form></section>';
    if(q&&!isAx){el.innerHTML=h+'<section class="panel" style="margin-top:10px"><div class="empty">Searching…</div></section>';bindFind();
      return fetch('api/paper-search?q='+encodeURIComponent(P.q.trim())).then(function(r){return r.json()}).then(function(S){
        var rows=(S.papers||[]).filter(function(p){return !hv||(hv==='linked'?p.tier==='linked':p.h&&p.h[hv])}).map(function(p,i){var sn=esc(p.s||'').replace(/\[\[/g,'<mark>').replace(/\]\]/g,'</mark>');
          return '<tr><td class="num" style="color:var(--mute)">'+(i+1)+'</td><td style="max-width:640px">'+plink(p)+(sn?'<div style="font-size:12px;color:var(--mute);margin-top:2px">'+sn+'</div>':'')+'</td><td class="mono">'+(p.y||'')+'</td><td>'+badges(p.h,p.tier==='linked')+'</td><td class="num">'+n(p.c)+'</td></tr>'});
        el.innerHTML=h+'<section class="panel" style="margin-top:10px"><p style="margin:0 0 8px;font-size:13px">'+(S.error?'<b>Query error:</b> '+esc(S.error):'<b>'+n(S.total)+'</b> papers, best first'+(S.mode==='word'?' (words: title counts 8× abstract)':' (meaning + words)'))+' · word part sent as <code>'+esc(S.fts)+'</code></p>'+
          Z.tbl(['>#','Paper','Year','Library','>Citations'],rows,'No papers match.')+
          '<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">'+(S.mode==='word'?'Word search only, not meaning search (the meaning index is missing or still building): every word is cut to a stem and must appear (workers → work*). Synonyms are not found by themselves: write them out, e.g. <code>"digital employee" * OR "digital worker" * OR "AI coworker" *</code> (quotes = phrase, * after the quote = prefix; OR, AND, NOT, parentheses work).':'Meaning + words: the query is embedded (e5-small) and compared with the title+abstract vectors of the papers indexed so far, then fused with the word matches (reciprocal rank fusion). Papers not yet in the vector index (older, or outside cs.CL/AI/LG/SE/IR/CV and stat.ML) are found by words only. Quotes, * , OR/AND/NOT still work for the word part.')+'</p></section>';bindFind();Z.saveTopic&&!S.error&&Z.saveTopic(el,P.q.trim())})}
    var rows=R.slice(0,lim).map(function(p,i){
      var g=growth(p);
      return '<tr><td class="num" style="color:var(--mute)">'+(i+1)+'</td><td style="max-width:520px">'+plink(p)+' '+badges(p.h,p.tier==='linked')+'</td><td class="mono">'+(p.y||'')+'</td><td><small>'+esc(kindLab(p.k))+'</small></td>'+
        '<td class="num">'+n(p.c)+'</td><td class="num" title="last 12 months ≈ '+n(Math.round(last(p,12)))+', the 12 before ≈ '+n(Math.round(win(p,12,24)))+(age(p)&&age(p)<30?'; '+n(Math.round(rate(p)))+' per month since published':'')+'">'+n(Math.round(last(p,W)))+(g>=1.5&&last(p,12)>=30?' <small style="color:var(--c2)">↑</small>':g&&g<0.67&&win(p,12,24)>=100?' <small style="color:var(--c4)">↓</small>':'')+'</td>'+
        '<td>'+spark(p.by,p.y)+'</td><td class="num" title="cited by '+p.b+' model tech reports in the registry">'+(p.b||'')+'</td><td class="num">'+(p.fw!=null?(+p.fw).toFixed(p.fw>=10?0:1):'')+'</td></tr>'});
    h+='<section class="panel" style="margin-top:10px">'+Z.tbl(['>#','Paper','Year','Kind','>Total','>Last '+W+' mo','Per year','>By model reports','>FWCI'],rows,'No papers match.')+
      (D.total>lim?'<p><a href="'+esc(link({n:String(lim+200)}))+'">Show more ('+n(D.total-lim)+' left)</a></p>':'')+
      '<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">Counts from OpenAlex, which gives them per calendar year: rolling windows spread each year evenly over its months (estimate). ↑/↓ = last 12 months vs the 12 before (×1.5 / ×0.67). '+
      '"Young and fast" = papers from '+(CY-1)+'–'+CY+' by citations per month since publication. Bars: per year, '+CY+' scaled to a full year (lighter). '+
      '"By model reports" = how many model tech reports in the registry cite the paper: the builders\' vote. FWCI 1.0 = average for the field and year. '+
      (hv?'':'Without a Library filter only papers with citation counts or builder citations are ranked; pick a Library number or search to see the rest.')+'</p></section>';
    el.innerHTML=h;bindFind();
    function bindFind(){var f=el.querySelector('#pq');if(f)f.onsubmit=function(e){e.preventDefault();location.hash=link({q:f.q.value.trim(),n:''})}}
  })}

function bars(by,y0){
  var ys=[];for(var y=Math.max(y0||2010,CY-15);y<=CY;y++)ys.push(y);
  var v=ys.map(function(y){return (by&&by[y])||0}),mx=Math.max.apply(null,v.concat([1]));
  var W=560,H=140,B=20,L=40,bw=(W-L)/ys.length;
  var s='<svg viewBox="0 0 '+W+' '+H+'" style="width:100%;max-width:'+W+'px;height:auto" role="img" aria-label="Citations per year">';
  [0,mx].forEach(function(t){var y=H-B-(H-B-6)*t/mx;s+='<line x1="'+L+'" x2="'+W+'" y1="'+y+'" y2="'+y+'" stroke="var(--line)"/><text x="'+(L-4)+'" y="'+(y+3)+'" text-anchor="end" font-size="10" fill="var(--mute)">'+n(t)+'</text>'});
  v.forEach(function(x,i){var h=(H-B-6)*x/mx,X=L+i*bw;s+='<rect x="'+(X+1).toFixed(1)+'" y="'+(H-B-h).toFixed(1)+'" width="'+Math.max(1,bw-2).toFixed(1)+'" height="'+h.toFixed(1)+'" fill="var(--c1)"'+(ys[i]===CY?' opacity=".5"':'')+'><title>'+ys[i]+': '+n(x)+(ys[i]===CY?' (so far)':'')+'</title></rect>';
    if(ys.length<=16||i%2===0)s+='<text x="'+(X+bw/2).toFixed(1)+'" y="'+(H-6)+'" text-anchor="middle" font-size="10" fill="var(--mute)">'+String(ys[i]).slice(2)+'</text>'});
  return s+'</svg>'}

function page(el,ax){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return fetch('api/paper?id='+encodeURIComponent(ax)).then(function(r){return r.ok?r.json():null}).then(function(p){
    if(!p){el.innerHTML='<section class="panel detail"><div class="empty">Paper '+esc(ax)+' is not in the registry yet. <a href="https://arxiv.org/abs/'+esc(ax)+'" target="_blank" rel="noopener">Open on arXiv</a> · <a href="'+Z.link('papers')+'">All papers</a></div></section>';return}
    var au=p.authors||[],auh=au.length?esc(au.slice(0,8).join(', '))+(au.length>8?' and '+(au.length-8)+' more':''):'';
    var h='<div class="dh"><div><p style="margin:0 0 6px"><a href="'+Z.link('papers')+'">← All papers</a></p><h2>'+esc(p.t)+'</h2>'+
      '<div class="sub">'+(p.y?'<span>'+p.y+'</span>':'')+(auh?'<span>'+auh+'</span>':'')+'</div>'+
      '<div class="sub"><a href="https://arxiv.org/abs/'+esc(p.ax)+'" target="_blank" rel="noopener">arXiv '+esc(p.ax)+'</a><a href="api/paper-pdf?id='+encodeURIComponent(p.ax)+'" target="_blank" rel="noopener">PDF (library)</a><a href="'+esc(Z.link('read',p.ax))+'">Read paragraph by paragraph</a></div></div></div>';
    var tiles=[['Citations',n(p.c)||'not fetched'],[CY+' so far',n((p.by||{})[CY]||0)],['FWCI',p.fw!=null?(+p.fw).toFixed(1):'–'],['Percentile',p.pct!=null?Math.round(p.pct*100)+'%':'–'],
      ['Cited by model reports',String((p.citedby||[]).filter(function(x){return x.tr}).length)],['Cited by (in registry)',String((p.citedby||[]).length)]];
    h+='<section class="panel" style="margin-top:10px;display:flex;gap:24px;flex-wrap:wrap">'+tiles.map(function(t){return '<div><div style="font-size:12px;color:var(--mute)">'+t[0]+'</div><div style="font-size:20px;font-weight:600">'+t[1]+'</div></div>'}).join('')+'</section>';
    if(p.by&&Object.keys(p.by).length)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Citations per year <small>OpenAlex; '+CY+' is partial (lighter)</small></h3>'+bars(p.by,p.y)+'</section>';
    var txt=p.hfsum||p.abs;
    if(txt)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">'+(p.hfsum?'Summary <small>Hugging Face</small>':'Abstract')+'</h3><p style="max-width:90ch;line-height:1.5">'+esc(txt)+'</p></section>';
    var links=[];
    (p.models||[]).forEach(function(m){links.push('<a class="fl vchip" href="'+esc(Z.link('model',m.slug))+'" title="'+esc(m.role)+'">'+esc(m.slug)+'</a>')});
    (p.datasets||[]).forEach(function(d){links.push('<a class="fl vchip" href="'+esc(Z.link('dataset',String(d.id)))+'">'+esc(d.name)+'</a>')});
    (p.benches||[]).forEach(function(b){links.push('<a class="fl vchip" href="'+esc(Z.link('bench',b))+'">'+esc(b)+'</a>')});
    (p.ideas||[]).forEach(function(i){links.push('<span class="vchip" title="'+esc(i.role)+'">💡 '+esc(i.name)+'</span>')});
    if(links.length)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">In the registry <small>models, datasets, benchmarks and ideas from this paper</small></h3><div class="chips">'+links.join('')+'</div></section>';
    h+='<section class="panel detail" id="pideas" style="margin-top:10px"><h3 class="h3">Ideas and claims from this paper</h3><div class="empty">Loading…</div></section>';
    function ptab(L,empty){return Z.tbl(['Paper','Year','>Citations',''],L.slice(0,60).map(function(x){return '<tr><td>'+plink(x)+'</td><td class="mono">'+(x.y||'')+'</td><td class="num">'+n(x.c)+'</td><td>'+(x.tr?'<small style="color:var(--c2)">model report</small>':'')+'</td></tr>'}),empty)+(L.length>60?'<p><small>showing 60 of '+L.length+'</small></p>':'')}
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Cited by <small>'+(p.citedby||[]).length+' papers in the registry, newest first</small></h3>'+ptab(p.citedby||[],'No paper in the registry cites it yet.')+'</section>';
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">References <small>'+(p.refs||[]).length+' in the registry'+(p.refs_raw?', '+p.refs_raw+' not resolved':'')+', most cited first</small></h3>'+ptab(p.refs||[],'References not parsed yet (needs the LaTeX source: zoo paper parse + load).')+'</section>';
    el.innerHTML=h;Z.readBtn&&Z.readBtn(el,p.ax);
    var DC={positive:['works','var(--c2)'],negative:['does not work','var(--c4)'],neutral:['no clear effect','var(--mute)'],mixed:['mixed','var(--c3)']};
    fetch('api/paper-ideas?id='+encodeURIComponent(p.ax)).then(function(r){return r.ok?r.json():null}).then(function(I){
      var box=el.querySelector('#pideas');if(!box||!I)return;
      var nc=0;I.ideas.forEach(function(i){nc+=i.claims.length});
      var body;
      if(!I.labelled)body='<div class="empty">Not labelled yet: no ideas or claims extracted from this paper. <a href="'+esc(Z.link('read',p.ax))+'">Open the reading view</a>.</div>';
      else if(!I.ideas.length)body='<div class="empty">Labelled, but no idea matched the registry.</div>';
      else body=I.ideas.map(function(i){
        return '<div style="margin:8px 0"><a href="'+esc(Z.link('idea',i.slug))+'"><b>'+esc(i.name)+'</b></a> <small style="color:var(--mute)">'+i.n+' paragraphs · <a href="'+esc(Z.link('read',p.ax,{idea:i.slug}))+'">read</a></small>'+
          i.claims.map(function(c){var d=DC[c.direction]||DC.neutral,vs=c.vs?'<a href="'+esc(Z.link('idea',c.vs))+'">'+esc(c.vs_name||c.vs)+'</a>':(c.vs_name?esc(c.vs_name):'');
            return '<div style="font-size:13px;margin:3px 0;padding-left:8px;border-left:3px solid '+d[1]+';max-width:110ch"><b style="color:'+d[1]+'">'+d[0]+'</b>'+(vs?' vs '+vs:'')+(c.outcome?' <span style="color:var(--mute)">on '+esc(c.outcome)+'</span>':'')+': '+esc(c.claim)+' <small style="color:var(--mute)">'+esc(c.basis||'')+'</small></div>'}).join('')+'</div>'}).join('');
      box.innerHTML='<h3 class="h3">Ideas and claims from this paper <small>'+I.ideas.length+' ideas, '+nc+' claims</small></h3>'+body});
  })}

Z.view('papers',{title:'Papers',nav:true,render:function(el,arg,P){return index(el,P||{})}});
Z.view('paper',{title:'Paper',nav:false,group:'papers',render:function(el,arg){if(!arg){location.replace(Z.link('papers'));return}return page(el,arg)}});
})();
