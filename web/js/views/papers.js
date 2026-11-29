/* papers.js: the Papers tab (#/papers) and one page per paper (#/paper/<arxiv id>).
   Data: GET /api/papers (list with citation signals), /api/paper?id= (refs, cited by, links), /api/paper-pdf?id= (library PDF).
   Signals: total citations and per year (OpenAlex), FWCI (field-normalised, 1 = field average), builder citations (cited by a model
   tech report in the registry), models / datasets that come from the paper. Raw totals favour old and survey papers, so "now"
   (citations this year) is the default sort. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var LIST=null;
function list(){return LIST||(LIST=fetch('api/papers').then(function(r){if(!r.ok)throw new Error('api/papers '+r.status);return r.json()}))}
window.addEventListener('zoo:dbchange',function(){LIST=null});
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
  P=P||{};var kind=P.k||'',sort=P.sort||'now',W=P.w==='12'?12:24,q=(P.q||'').toLowerCase(),lim=+P.n||100;
  el.innerHTML='<section class="panel detail"><div class="empty">Loading papers…</div></section>';
  return list().then(function(D){
    var A=D.papers;
    var R=A.filter(function(p){return (!kind||p.k===kind)&&(!q||(p.t||'').toLowerCase().indexOf(q)>=0||(p.ax||'')===q)});
    if(sort!=='new')R=R.filter(function(p){return p.c!=null||p.b});
    var key={now:function(p){return last(p,W)},rising:function(p){return last(p,12)>=30?growth(p):0},young:function(p){return p.y&&p.y>=CY-1?rate(p):0},builder:function(p){return p.b*1e7+(p.c||0)},
      total:function(p){return p.c||0},fwci:function(p){return (p.c||0)>=20?(p.fw||0):0},new:function(p){return (p.y||0)*1e7+(p.c||0)}}[sort]||function(p){return last(p,W)};
    R.sort(function(a,b){return key(b)-key(a)});
    function link(o){var p={k:kind,sort:sort,w:W===12?'12':'',q:P.q||''};for(var k in o)p[k]=o[k];for(var k2 in p)if(!p[k2]||(k2==='sort'&&p[k2]==='now'))delete p[k2];return Z.link('papers','',p)}
    function chip(on,href,t){return '<a class="chip" href="'+esc(href)+'" aria-pressed="'+on+'" style="text-decoration:none">'+t+'</a>'}
    var cnt={};A.forEach(function(p){cnt[p.k]=(cnt[p.k]||0)+1});
    var h='<div class="dh"><div><h2>Papers <small style="font-weight:400;color:var(--mute)">which papers the field builds on, and when</small></h2><div class="sub"><span>'+n(A.length)+' papers</span><span>'+n(D.with_counts)+' with citation counts</span><span>'+D.tech_reports+' model tech reports as "builders"</span></div></div></div>';
    h+='<section class="panel" style="margin-top:10px;display:flex;flex-direction:column;gap:8px">'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Kind</b>'+chip(!kind,link({k:'',n:''}),'All')+KINDS.map(function(k){return chip(kind===k[0],link({k:k[0],n:''}),k[1]+' <small>'+n(cnt[k[0]]||0)+'</small>')}).join('')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Window</b>'+chip(W===24,link({w:'',n:''}),'Last 24 months')+chip(W===12,link({w:'12',n:''}),'Last 12 months')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Sort</b>'+SORTS.map(function(s){return chip(sort===s[0],link({sort:s[0],n:''}),s[1])}).join('')+'</div>'+
      '<form class="chips" id="pq"><b style="font-size:12px;align-self:center;width:60px">Find</b><input name="q" value="'+esc(P.q||'')+'" placeholder="title words or arXiv id" style="font:inherit;font-size:13px;padding:3px 8px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink);width:280px"></form></section>';
    var rows=R.slice(0,lim).map(function(p,i){
      var g=growth(p);
      return '<tr><td class="num" style="color:var(--mute)">'+(i+1)+'</td><td style="max-width:520px">'+plink(p)+'</td><td class="mono">'+(p.y||'')+'</td><td><small>'+esc(kindLab(p.k))+'</small></td>'+
        '<td class="num">'+n(p.c)+'</td><td class="num" title="last 12 months ≈ '+n(Math.round(last(p,12)))+', the 12 before ≈ '+n(Math.round(win(p,12,24)))+(age(p)&&age(p)<30?'; '+n(Math.round(rate(p)))+' per month since published':'')+'">'+n(Math.round(last(p,W)))+(g>=1.5&&last(p,12)>=30?' <small style="color:var(--c2)">↑</small>':g&&g<0.67&&win(p,12,24)>=100?' <small style="color:var(--c4)">↓</small>':'')+'</td>'+
        '<td>'+spark(p.by,p.y)+'</td><td class="num" title="cited by '+p.b+' model tech reports in the registry">'+(p.b||'')+'</td><td class="num">'+(p.fw!=null?(+p.fw).toFixed(p.fw>=10?0:1):'')+'</td></tr>'});
    h+='<section class="panel" style="margin-top:10px">'+Z.tbl(['>#','Paper','Year','Kind','>Total','>Last '+W+' mo','Per year','>By model reports','>FWCI'],rows,'No papers match.')+
      (R.length>lim?'<p><a href="'+esc(link({n:String(lim+200)}))+'">Show more ('+n(R.length-lim)+' left)</a></p>':'')+
      '<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">Counts from OpenAlex, which gives them per calendar year: rolling windows spread each year evenly over its months (estimate). ↑/↓ = last 12 months vs the 12 before (×1.5 / ×0.67). '+
      '"Young and fast" = papers from '+(CY-1)+'–'+CY+' by citations per month since publication. Bars: per year, '+CY+' scaled to a full year (lighter). '+
      '"By model reports" = how many model tech reports in the registry cite the paper: the builders\' vote. FWCI 1.0 = average for the field and year. '+
      'Only papers the registry knows are listed (models, datasets, benchmarks and their references), not all of arXiv.</p></section>';
    el.innerHTML=h;
    var f=el.querySelector('#pq');if(f)f.onsubmit=function(e){e.preventDefault();location.hash=link({q:f.q.value.trim(),n:''})};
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
    function ptab(L,empty){return Z.tbl(['Paper','Year','>Citations',''],L.slice(0,60).map(function(x){return '<tr><td>'+plink(x)+'</td><td class="mono">'+(x.y||'')+'</td><td class="num">'+n(x.c)+'</td><td>'+(x.tr?'<small style="color:var(--c2)">model report</small>':'')+'</td></tr>'}),empty)+(L.length>60?'<p><small>showing 60 of '+L.length+'</small></p>':'')}
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Cited by <small>'+(p.citedby||[]).length+' papers in the registry, newest first</small></h3>'+ptab(p.citedby||[],'No paper in the registry cites it yet.')+'</section>';
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">References <small>'+(p.refs||[]).length+' in the registry'+(p.refs_raw?', '+p.refs_raw+' not resolved':'')+', most cited first</small></h3>'+ptab(p.refs||[],'References not parsed yet (needs the LaTeX source: zoo paper parse + load).')+'</section>';
    el.innerHTML=h;
  })}

Z.view('papers',{title:'Papers',nav:true,render:function(el,arg,P){return index(el,P||{})}});
Z.view('paper',{title:'Paper',nav:false,group:'papers',render:function(el,arg){if(!arg){location.replace(Z.link('papers'));return}return page(el,arg)}});
})();
