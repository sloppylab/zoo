/* dcompare.js: compare 2 to 6 pretraining datasets from published ablations. Route: #/dcompare/<id>,<id>,...  (?pair=<id>,<id> picks the head-to-head pair)
   An id is a registry dataset id, or l:<label> for an ablation label not linked to a dataset yet.
   Data: /api/dataset-compare?ids= (zoo report data --compare). Fairness rule: only inside one setup (same paper, table, harness, model size, token budget).
   Also owns the dataset compare tray (Z.dpick, Z.dpickBtn) and the small shared helpers Z.dviz used by data.js. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,num=Z.fmt.params;
var MAXD=6;
var NA='<span style="color:var(--na)">—</span>';

/* ---------- dataset compare picks (own tray, own storage key) ---------- */
Z.dpick=(function(){
  var KEY='zoo.dpick';
  function read(){try{var a=JSON.parse(localStorage.getItem(KEY)||'[]');return Array.isArray(a)?a.slice(0,MAXD):[]}catch(e){return []}}
  function write(a){try{localStorage.setItem(KEY,JSON.stringify(a))}catch(e){}window.dispatchEvent(new CustomEvent('zoo:dpick'))}
  return {max:MAXD,list:read,has:function(k){return read().indexOf(String(k))>=0},
    toggle:function(k){k=String(k);var a=read(),i=a.indexOf(k);if(i>=0){a.splice(i,1);write(a);return true}if(a.length>=MAXD)return false;a.push(k);write(a);return true},
    remove:function(k){write(read().filter(function(x){return x!==String(k)}))},clear:function(){write([])}};
})();
Z.dpickBtn=function(key){var on=Z.dpick.has(key);return '<button type="button" class="pickbtn" data-dkey="'+esc(key)+'" aria-pressed="'+on+'" title="Add to the dataset compare tray (max '+MAXD+')">'+(on?'✓ compare':'+ compare')+'</button>'};
document.addEventListener('click',function(e){var b=e.target.closest&&e.target.closest('.pickbtn[data-dkey]');if(!b)return;e.preventDefault();e.stopPropagation();
  if(!Z.dpick.toggle(b.dataset.dkey))alert('Dataset compare holds at most '+MAXD+' datasets.')},true);
var NAMES={};   /* key -> display name, filled by the views */
function tray(){
  var t=document.getElementById('dtray');
  if(!t){t=document.createElement('div');t.id='dtray';document.body.appendChild(t)}
  var L=Z.dpick.list(),on=/^#\/(datasets?|dcompare|data)(\/|\?|$)/.test(location.hash);
  t.hidden=!L.length||!on;
  t.innerHTML=L.length?'<div class="in"><span class="tt">Compare datasets ('+L.length+'/'+MAXD+')</span>'+L.map(function(k){return '<span class="tc"><span>'+esc(NAMES[k]||k)+'</span><button data-drm="'+esc(k)+'" aria-label="Remove from dataset compare" title="Remove">×</button></span>'}).join('')+'<button class="chip" id="dtrayclear">Clear</button>'+(L.length>=2?'<a class="go" href="'+Z.link('dcompare',L.join(','))+'">Compare datasets</a>':'<span class="tt go">pick one more</span>')+'</div>':'';
  t.querySelectorAll('[data-drm]').forEach(function(b){b.onclick=function(){Z.dpick.remove(b.dataset.drm)}});
  var c=t.querySelector('#dtrayclear');if(c)c.onclick=function(){Z.dpick.clear()};
  document.querySelectorAll('.pickbtn[data-dkey]').forEach(function(b){var o=Z.dpick.has(b.dataset.dkey);b.setAttribute('aria-pressed',o);b.textContent=o?'✓ compare':'+ compare'});
  document.body.classList.toggle('has-dtray',!t.hidden);
}
window.addEventListener('zoo:dpick',tray);window.addEventListener('hashchange',tray);window.addEventListener('storage',function(e){if(e.key==='zoo.dpick')tray()});
document.addEventListener('DOMContentLoaded',tray);
Z.dtray=tray;

/* ---------- shared helpers ---------- */
var CACHE={};
function getJson(u){return CACHE[u]||(CACHE[u]=fetch(u).then(function(r){return r.json().then(function(j){if(!r.ok)throw new Error(j&&j.error||('HTTP '+r.status));return j})}))}
var D=Z.dviz={
  report:function(){return getJson('api/report/data')},
  invalidate:function(){CACHE={}},
  /* ablation label -> registry dataset id (from the quality rows each dataset carries) */
  labelIds:function(DS){var m={};Object.keys(DS).forEach(function(id){(DS[id].quality||[]).forEach(function(q){if(q.lbl&&m[q.lbl]==null)m[q.lbl]=DS[id].id})});return m},
  short:function(p){return String(p||'').split(/[:—–]| -- /)[0].trim()},
  /* sequential-around-50% colour: blue above, amber below, text stays readable in both themes */
  heat:function(p){if(p==null)return 'transparent';var d=Math.min(1,Math.abs(p-.5)*2),col=p>=.5?'var(--c1)':'var(--c3)';return 'color-mix(in srgb,'+col+' '+Math.round(8+d*52)+'%,var(--panel))'},
  css:function(){
    if(document.getElementById('dc-css'))return;
    var s=document.createElement('style');s.id='dc-css';
    s.textContent=[
    '#dtray{position:fixed;left:0;right:0;bottom:0;z-index:16;background:var(--panel);border-top:1px solid var(--line);box-shadow:0 -4px 16px rgba(0,0,0,.18);padding:8px max(16px,env(safe-area-inset-left,0px))}#dtray[hidden]{display:none}',
    '#dtray .in{max-width:1500px;margin:0 auto;display:flex;flex-wrap:wrap;gap:6px 8px;align-items:center}#dtray .tt{color:var(--mute);font-size:12px;margin-right:4px}',
    '#dtray .tc{display:inline-flex;gap:4px;align-items:center;border:1px solid var(--line);background:var(--bg);border-radius:99px;padding:2px 4px 2px 10px;font-size:12px}#dtray .tc button{font:inherit;border:0;background:none;color:var(--mute);cursor:pointer;padding:0 6px}#dtray .go{margin-left:auto;font-weight:600}',
    'body.has-dtray{padding-bottom:56px}body.has-tray.has-dtray #dtray{bottom:44px}',
    '.dc section.panel{margin-bottom:14px}.dc h2.sec{font-size:17px;margin:0 0 4px}.dc .sec-sub{color:var(--mute);margin:0 0 10px;max-width:95ch;font-size:13px}',
    '.dc .chips2{display:flex;flex-wrap:wrap;gap:8px;margin-bottom:10px}.dc .dchip{display:flex;gap:8px;align-items:center;border:1px solid var(--line);border-left:5px solid var(--mcol);border-radius:6px;padding:5px 8px;background:var(--bg)}.dc .dchip small{display:block;color:var(--mute);font-size:11px}.dc .dchip button{font:inherit;border:0;background:none;color:var(--mute);cursor:pointer;font-size:16px}',
    '.dc .addbox{position:relative;min-width:240px;align-self:center}.dc .sugg{position:absolute;top:100%;left:0;right:0;z-index:12;background:var(--panel);border:1px solid var(--line);border-radius:6px;box-shadow:0 6px 18px rgba(0,0,0,.25);max-height:300px;overflow:auto}',
    '.dc .sugg button{display:flex;justify-content:space-between;gap:8px;width:100%;font:inherit;background:none;border:0;color:var(--ink);padding:6px 10px;cursor:pointer;text-align:left}.dc .sugg button:hover,.dc .sugg button.on{background:var(--soft)}',
    '.dc .vrow{padding:10px 0;border-bottom:1px solid var(--line)}.dc .vrow:last-child{border-bottom:0}.dc .vh{font-family:var(--font-head);font-size:16px;font-weight:600}.dc .vh .dot,.dc .dot{display:inline-block;width:10px;height:10px;border-radius:2px;margin-right:5px;vertical-align:baseline}',
    '.dc .split{display:flex;gap:2px;height:14px;margin:7px 0 4px}.dc .split i{display:block;min-width:3px;border-radius:3px}.dc .splitl{display:flex;justify-content:space-between;font-size:12px;color:var(--mute);gap:8px;flex-wrap:wrap}',
    '.dc .warn{background:var(--soft);border-left:3px solid var(--part);padding:7px 12px;border-radius:0 6px 6px 0;margin:6px 0;font-size:13px}.dc .bad{border-left-color:var(--closed)}.dc .info{border-left-color:var(--c1)}',
    '.dc .grp{border:1px solid var(--line);border-radius:6px;margin:8px 0;background:var(--panel)}.dc .grp>summary{cursor:pointer;padding:8px 12px;font-weight:600;display:flex;gap:8px;flex-wrap:wrap;align-items:baseline}.dc .grp>summary small{font-weight:400;color:var(--mute)}.dc .grp .gb{padding:0 12px 10px}',
    '.dc .dv{display:grid;grid-template-columns:minmax(120px,190px) 54px minmax(160px,1fr) 54px 56px;gap:4px 8px;align-items:center;font-size:13px;margin-top:6px}.dc .dv .hd{font-size:11px;color:var(--mute);text-transform:uppercase;letter-spacing:.04em}',
    '.dc .dv .lab{overflow-wrap:anywhere}.dc .dv .num{font-family:var(--font-mono);font-size:12px;text-align:right}.dc .dv .ax{position:relative;height:16px;border-left:1px solid var(--line);border-right:1px solid var(--line);background:linear-gradient(var(--line),var(--line)) center/1px 100% no-repeat}',
    '.dc .dv .ax b{position:absolute;top:3px;height:10px}.dc .dv .ax b.r{left:50%;border-radius:0 4px 4px 0}.dc .dv .ax b.l{right:50%;border-radius:4px 0 0 4px}.dc .agg{font-size:10px;border:1px solid var(--line);border-radius:4px;padding:0 4px;color:var(--mute);margin-left:4px}',
    '.dc .hm{border-collapse:separate;border-spacing:2px;min-width:0;width:auto}.dc .hm td,.dc .hm th{border:0;padding:6px 8px;text-align:center;font-family:var(--font-mono);font-size:12px;min-width:64px}.dc .hm th{background:none;text-transform:none;letter-spacing:0;font-family:var(--font-body)}.dc .hm th.rl{text-align:right}.dc .hm td.self{background:var(--soft);color:var(--mute)}',
    '.dc .spec th.sp{width:150px;background:var(--soft)}.dc .spec td{overflow-wrap:anywhere}.dc .spec .v a{margin-right:8px;white-space:nowrap}.dc .spec .tag{display:inline-block;border:1px solid var(--line);border-radius:99px;padding:0 8px;margin:1px 4px 1px 0;font-size:12px;text-decoration:none}',
    '.dc .scalebox svg{max-width:820px;width:100%;height:auto;display:block}.dc .lg{display:flex;gap:12px;flex-wrap:wrap;font-size:12px;margin:6px 0}.dc .caveats li{margin:4px 0}.dc .mut{color:var(--mute)}',
    '.dc .tabnote{font-size:12px;color:var(--mute)}'
    ].join('\n');document.head.appendChild(s)}
};

/* ---------- view ---------- */
var COL=function(i){return 'var(--c'+(i+1)+')'};
var TARGET=/dolma ?3|smollm-?corpus/i;
function dname(DS,key){if(key.indexOf('l:')===0)return key.slice(2);var d=DS[key];return d?d.name:key}
function dlink(DS,key,i){var n=esc(dname(DS,key));return '<span class="dot" style="background:'+COL(i)+'"></span>'+(DS[key]?'<a href="'+Z.link('dataset',key)+'">'+n+'</a>':n)}
function setupLabel(s){return esc(D.short(s.paper))+' · '+(s.params?num(s.params)+' params':'? params')+' · '+(s.tokens?num(s.tokens)+' tokens':'? tokens')}
function sgn(x){return (x>0?'+':'')+(+x).toFixed(Math.abs(x)<10?2:1)}

function verdict(P,A,B,ia,ib,DS){
  var n=P.shared_setups,an=esc(dname(DS,A)),bn=esc(dname(DS,B)),dot=function(i){return '<span class="dot" style="background:'+COL(i)+'"></span>'};
  var h='<div class="vrow"><div class="vh">';
  if(!n){
    h+=dot(ia)+an+' vs '+dot(ib)+bn+': <span style="color:var(--closed)">no shared setup, cannot be compared</span></div>';
    var common=P.papers_a.filter(function(p){return P.papers_b.indexOf(p)>=0});
    h+='<div class="warn bad">No published ablation trains both on the same model size and token budget'+(common.length?', although both appear in '+common.map(function(p){return '<i>'+esc(D.short(p))+'</i>'}).join(', ')+' under different setups':'')+'. Scores from different papers are never compared. '+
      (common.length?'':'To compare them we would need a paper that trains both: ')+'<br><span class="mut">'+an+' appears in: '+(P.papers_a.length?P.papers_a.map(function(p){return esc(D.short(p))}).join('; '):'no ablation paper')+'.<br>'+bn+' appears in: '+(P.papers_b.length?P.papers_b.map(function(p){return esc(D.short(p))}).join('; '):'no ablation paper')+'.</span></div></div>';
    return h;
  }
  var a=P.a_setup_wins,b=P.b_setup_wins,t=P.setup_ties,w=function(x,y){return dot(x)+(x===ia?an:bn)};
  if(a>b)h+=w(ia)+' beats '+dot(ib)+bn+' in '+a+' of '+n+' shared setup'+(n>1?'s':'');
  else if(b>a)h+=w(ib)+' beats '+dot(ia)+an+' in '+b+' of '+n+' shared setup'+(n>1?'s':'');
  else h+=dot(ia)+an+' and '+dot(ib)+bn+' are level: '+a+' wins each in '+n+' shared setup'+(n>1?'s':'');
  h+='</div><div class="split" role="img" aria-label="'+an+' wins '+a+', ties '+t+', '+bn+' wins '+b+'">'+(a?'<i style="flex:'+a+';background:'+COL(ia)+'"></i>':'')+(t?'<i style="flex:'+t+';background:var(--na)"></i>':'')+(b?'<i style="flex:'+b+';background:'+COL(ib)+'"></i>':'')+'</div>'+
    '<div class="splitl"><span>'+an+' '+a+'</span><span>'+(t?t+' tied':'')+'</span><span>'+b+' '+bn+'</span></div>'+
    '<div class="tabnote">A setup is won by the dataset that wins more of its single benchmarks. '+(P.aggregate_a_wins+P.aggregate_b_wins+P.aggregate_ties?'Aggregate rows (CORE, macro averages) are shown separately: '+an+' '+P.aggregate_a_wins+' · '+bn+' '+P.aggregate_b_wins+(P.aggregate_ties?' · '+P.aggregate_ties+' tied':'')+'. ':'')+'Shared papers: '+P.shared_papers.map(function(p){return esc(D.short(p))}).join('; ')+'.</div>';
  if(n<3)h+='<div class="warn">Thin evidence: only '+n+' shared setup'+(n>1?'s':'')+'.</div>';
  if(P.datadecide_setups*2>n&&P.datadecide_setups>0)h+='<div class="warn">'+P.datadecide_setups+' of '+n+' shared setups come from DataDecide, which trains 24 near-identical dataset variants at many sizes; it can dominate a tally. Look at the per-setup list before trusting the headline.</div>';
  h+='</div>';return h;
}

function h2h(J,A,B,ia,ib,DS){
  var P=J.pairs.filter(function(p){return (p.a===A&&p.b===B)||(p.a===B&&p.b===A)})[0];
  if(!P||!P.shared_setups)return '<div class="empty">No shared setup for this pair.</div>';
  var flip=P.a!==A,byPaper={},GM=0;
  P.per_setup.forEach(function(ps){J.setups[ps.setup].benches.forEach(function(b){if(b.values[A]!=null&&b.values[B]!=null)GM=Math.max(GM,Math.abs(b.values[A]-b.values[B]))})});GM=GM||1;
  P.per_setup.forEach(function(ps){var s=J.setups[ps.setup];(byPaper[s.paper]=byPaper[s.paper]||[]).push({s:s,ps:ps})});
  var out='',first=true;
  Object.keys(byPaper).forEach(function(paper){
    var items=byPaper[paper],url=items[0].s.url;
    var open=first||items.length<=3;first=false;
    out+='<details class="grp"'+(open?' open':'')+'><summary>'+esc(paper)+(url?' <a href="'+esc(url)+'" target="_blank" rel="noopener" title="open the paper">paper ↗</a>':'')+' <small>'+items.length+' shared setup'+(items.length>1?'s':'')+(/DataDecide/.test(paper)?' · one of 24-variant sweeps, counts many times':'')+'</small></summary><div class="gb">';
    items.forEach(function(it){
      var s=it.s,rows=s.benches.filter(function(b){return b.values[A]!=null&&b.values[B]!=null});
      var mx=GM;
      var wa=flip?it.ps.b_wins:it.ps.a_wins,wb=flip?it.ps.a_wins:it.ps.b_wins;
      out+='<div style="margin-top:10px"><b>'+esc(s.params?num(s.params)+' params':'? params')+' · '+(s.tokens?num(s.tokens)+' tokens':'? tokens')+'</b> <span class="mut">· '+esc(s.setup||'')+(s.harness?' · '+esc(s.harness):'')+'</span> <span class="mut">· '+dlink(DS,A,ia)+' '+wa+' : '+wb+' '+dlink(DS,B,ib)+(it.ps.ties?' ('+it.ps.ties+' tied)':'')+'</span></div>'+
        '<div class="dv"><span class="hd">Benchmark</span><span class="hd num"><span class="dot" style="background:'+COL(ia)+'"></span>A</span><span class="hd" style="text-align:center">← '+esc(dname(DS,B).slice(0,14))+' ahead · '+esc(dname(DS,A).slice(0,14))+' ahead →</span><span class="hd num"><span class="dot" style="background:'+COL(ib)+'"></span>B</span><span class="hd num">Δ A−B</span>';
      rows.sort(function(x,y){return (x.aggregate?1:0)-(y.aggregate?1:0)||Math.abs(y.values[A]-y.values[B])-Math.abs(x.values[A]-x.values[B])});
      rows.forEach(function(b){var d=b.values[A]-b.values[B],w=Math.abs(d)/mx*50;
        var lump=(b.lumped||[]).filter(function(k){return k===A||k===B}).length;
        out+='<span class="lab">'+esc(b.bench)+(b.n_shot!=null?' <small class="mut">'+b.n_shot+'-shot</small>':'')+(b.aggregate?'<span class="agg" title="aggregate of other benchmarks; not counted as a win">avg</span>':'')+(lump?'<span class="agg" title="this dataset has several ablation labels here; the score is their mean">mean of labels</span>':'')+'</span><span class="num">'+(+b.values[A]).toFixed(1)+'</span>'+
          '<span class="ax" title="'+esc(b.bench+': '+dname(DS,A)+' '+b.values[A]+' vs '+dname(DS,B)+' '+b.values[B]+' ('+b.metric+')')+'">'+(d===0?'':'<b class="'+(d>0?'r':'l')+'" style="width:'+w.toFixed(1)+'%;background:'+(d>0?COL(ia):COL(ib))+'"></b>')+'</span><span class="num">'+(+b.values[B]).toFixed(1)+'</span><span class="num" style="color:'+(d===0?'var(--mute)':'var(--ink)')+'">'+sgn(d)+'</span>';
      });
      out+='</div>';
    });
    out+='</div></details>';
  });
  return out;
}

function matrixHtml(J,DS,keys){
  var h='<div class="tw" style="border:0"><table class="hm"><tr><th></th>'+keys.map(function(k,i){return '<th><span class="dot" style="background:'+COL(i)+'"></span>'+esc(dname(DS,k))+'</th>'}).join('')+'</tr>';
  keys.forEach(function(k,i){h+='<tr><th class="rl"><span class="dot" style="background:'+COL(i)+'"></span>'+esc(dname(DS,k))+'</th>';
    keys.forEach(function(k2,j){var c=J.matrix[i][j];
      if(i===j)h+='<td class="self">—</td>';
      else if(!c||!c.n)h+='<td title="no shared setup" style="color:var(--na)">no shared<br>setup</td>';
      else{var p=(c.wins+c.ties/2)/c.n;h+='<td style="background:'+D.heat(p)+'" title="'+esc(dname(DS,k)+' beats '+dname(DS,k2)+' in '+c.wins+' of '+c.n+' shared setups ('+c.ties+' tied)')+'"><b>'+c.wins+'</b>–'+c.losses+(c.ties?'<br><small>'+c.ties+' tied</small>':'<br><small>of '+c.n+'</small>')+'</td>'}});
    h+='</tr>'});
  return h+'</table></div><p class="tabnote">Row beats column: setups won – setups lost, out of the setups both share. Blue = row ahead, amber = row behind, grey = no shared setup.</p>';
}

function benchHtml(J,DS,keys){
  if(!J.bench_winners.length)return '<div class="empty">No benchmark is shared by two of these datasets in any setup.</div>';
  var rows=J.bench_winners.map(function(b){
    var mx=Math.max.apply(null,b.datasets.map(function(d){return Math.abs(d.median_delta)}).concat([.01]));
    return '<tr><td>'+esc(b.bench)+(b.aggregate?'<span class="agg">avg</span>':'')+'</td><td class="num">'+b.groups+'</td><td>'+(b.winner?dlink(DS,b.winner,keys.indexOf(b.winner)):'')+'</td><td>'+b.datasets.map(function(d){var i=keys.indexOf(d.key);return '<span title="'+esc(dname(DS,d.key)+': median delta to the mean of the selected datasets, best in '+d.wins+' of '+d.groups+' setups')+'" style="display:inline-block;margin-right:12px;white-space:nowrap"><span class="dot" style="background:'+COL(i)+'"></span><span class="mono">'+sgn(d.median_delta)+'</span> <small class="mut">'+d.wins+'/'+d.groups+'</small></span>'}).join('')+'</td></tr>'});
  return Z.tbl(['Benchmark','Setups','Winner (median Δ)','Median Δ to the mean of the selected · best in n/setups'],rows)+'<p class="tabnote">Δ is the score minus the mean of the selected datasets in the same setup, then the median over setups. Raw scores of different setups are never averaged.</p>';
}

/* ---- spec table: every value links into #/datasets filters ---- */
function qlink(q,txt,extra){return '<a href="'+Z.link('datasets','',Object.assign({q:q},extra||{}))+'" title="datasets matching '+esc(q)+'">'+esc(txt==null?q:txt)+'</a>'}
function specRows(DS,keys){
  var cell=function(f){return keys.map(function(k){var x=DS[k];return '<td class="v">'+(x?f(x)||NA:'<span class="mut">not in the registry (ablation label only)</span>')+'</td>'}).join('')};
  var R=[];
  R.push(['Tokens',function(x){return x.size_tokens!=null?'<a href="'+Z.link('datasets','',{sort:'size',kind:'all'})+'" title="datasets by size">'+num(x.size_tokens)+'</a>':null}]);
  R.push(['Documents / rows',function(x){var n=x.num_rows!=null?x.num_rows:x.size_samples!=null?x.size_samples:(x.splits&&x.splits.rows)||null;return n!=null?'<a href="'+Z.link('dataset',x.id)+'">'+num(n)+'</a>':null}]);
  R.push(['Languages',function(x){if(Z.lang&&x.langs&&x.langs.length)return Z.lang.dsHtml(x,12);if(!x.languages)return null;return String(x.languages).split(/[,;|]\s*/).slice(0,8).map(function(l){return '<a class="tag" href="'+Z.link('datasets','',{q:l,kind:'all'})+'">'+esc(l)+'</a>'}).join('')+(String(x.languages).split(/[,;|]/).length>8?' …':'')}]);
  R.push(['Kind / source',function(x){var t=[];if(x.kind)t.push('<a class="tag" href="'+Z.link('datasets','',{kind:String(x.kind).replace('?','')})+'">'+esc(x.kind)+'</a>');[x.domain,x.modality].filter(Boolean).forEach(function(v){t.push(qlink(v,v,{kind:'all'}))});(x.comps||[]).slice(0,4).forEach(function(c){if(c.name)t.push('<span class="mut" title="'+esc(c.name)+(c.share_pct!=null?' '+c.share_pct+'%':'')+'">'+esc(String(c.name).slice(0,30))+(c.share_pct!=null?' '+Math.round(c.share_pct)+'%':'')+'</span>')});return t.join(' ')||null}]);
  R.push(['License',function(x){var l=x.lic||x.license_raw;return l?qlink(l,l,{kind:'all'}):null}]);
  R.push(['Filtering / dedup',function(x){var p=x.pipe||[];if(!p.length)return null;return p.map(function(s){var t=String(s.t||'').replace(/_/g,' ');return '<a class="tag" href="'+Z.link('datasets','',{use:'pipe',q:s.tool||s.t,kind:'all'})+'" title="'+esc((s.tool||'')+(s.params?' '+s.params:''))+'">'+esc(t)+(s.tool?' · '+esc(String(s.tool).slice(0,22)):'')+'</a>'}).join('')}]);
  R.push(['Openness',function(x){var p=x.pipe||[],code=p.filter(function(s){return s.url||s.tool}).length,U=x.users||[],fo=U.filter(function(u){return u.cls==='fully_open'}).length,t=[];
    t.push(x.hf_id?'data: <a href="'+esc('https://huggingface.co/datasets/'+x.hf_id)+'" target="_blank" rel="noopener">public on HF'+(x.gated?' (gated)':'')+'</a>':'data: <span class="mut">no HF id</span>');
    t.push(p.length?'pipeline: <a href="'+Z.link('dataset',x.id)+'">'+code+' of '+p.length+' steps cite a tool or source</a>':'pipeline: <span class="mut">not recorded</span>');
    t.push(U.length?'<a href="'+Z.link('dataset',x.id)+'">used by '+U.length+' model'+(U.length>1?'s':'')+(fo?', '+fo+' fully open':'')+'</a>':'<span class="mut">no registry model linked</span>');return t.join('<br>')}]);
  R.push(['Data to',function(x){var d=(x.data_to||'').slice(0,10);return d?'<a href="'+Z.link('datasets','',{kind:'all'})+'" title="'+esc(x.data_dates_how||'newest data first')+'">'+d+'</a> <span class="mut">'+esc(Z.fmt.ago(d))+'</span>':null}]);
  R.push(['Papers',function(x){return (x.papers||[]).length?x.papers.map(function(p){return '<a href="'+esc(p.url)+'" target="_blank" rel="noopener">'+esc(String(p.title).slice(0,70))+'</a>'}).join('<br>'):null}]);
  R.push(['Published ablations',function(x){var q=x.quality||[];if(!q.length)return null;var ps={};q.forEach(function(r){ps[r.paper]=1});return '<a href="'+Z.link('dataset',x.id)+'">'+q.length+' scores · '+Object.keys(ps).length+' paper'+(Object.keys(ps).length>1?'s':'')+'</a>'}]);
  return '<div class="tw"><table class="spec"><thead><tr><th></th>'+keys.map(function(k,i){return '<th><span class="dot" style="background:'+COL(i)+'"></span>'+esc(dname(DS,k))+'</th>'}).join('')+'</tr></thead><tbody>'+R.map(function(r){return '<tr><th class="sp">'+r[0]+'</th>'+cell(r[1])+'</tr>'}).join('')+'</tbody></table></div>';
}

/* ---- scale view: score vs train tokens, one line per dataset ---- */
function scaleHtml(J,DS,keys){
  var S=J.scale;if(!S.length)return '<div class="empty">No ablation trains any of these datasets at two or more token budgets with the same model size and benchmark, so there is no scaling line to draw.</div>';
  var opts=S.map(function(s,i){var pts=Object.keys(s.series).reduce(function(a,k){return a+s.series[k].length},0);return '<option value="'+i+'">'+esc(D.short(s.paper)+' · '+s.bench+(s.params?' · '+num(s.params)+' params':'')+' ('+Object.keys(s.series).length+' datasets, '+pts+' points)')+'</option>'}).join('');
  return '<div class="scalebox"><select id="dc-scale" aria-label="Ablation to plot">'+opts+'</select><div id="dc-scale-fig"></div></div>';
}
function drawScale(el,J,DS,keys,idx){
  var s=J.scale[idx],ks=keys.filter(function(k){return s.series[k]}),W=760,H=300,L=46,R=120,T=14,B=44;
  var xs=[],ys=[];ks.forEach(function(k){s.series[k].forEach(function(p){xs.push(p.tokens);ys.push(p.value)})});
  var x0=Math.log(Math.min.apply(null,xs)),x1=Math.log(Math.max.apply(null,xs));if(x1-x0<1e-9){x0-=.5;x1+=.5}
  var lo=Math.min.apply(null,ys),hi=Math.max.apply(null,ys),pad=(hi-lo||1)*.12;lo-=pad;hi+=pad;
  var X=function(t){return L+(Math.log(t)-x0)/(x1-x0)*(W-L-R)},Y=function(v){return T+(1-(v-lo)/(hi-lo))*(H-T-B)};
  var g='';
  for(var i=0;i<=4;i++){var v=lo+(hi-lo)*i/4,y=Y(v);g+='<line x1="'+L+'" x2="'+(W-R)+'" y1="'+y+'" y2="'+y+'" stroke="var(--line)" stroke-width="1"/><text x="'+(L-6)+'" y="'+(y+4)+'" text-anchor="end" font-size="11" fill="var(--mute)">'+v.toFixed(1)+'</text>'}
  var tk={};xs.forEach(function(t){tk[t]=1});Object.keys(tk).map(Number).sort(function(a,b){return a-b}).forEach(function(t){var x=X(t);g+='<line x1="'+x+'" x2="'+x+'" y1="'+(H-B)+'" y2="'+(H-B+4)+'" stroke="var(--mute)"/><text x="'+x+'" y="'+(H-B+17)+'" text-anchor="middle" font-size="11" fill="var(--mute)">'+num(t)+'</text>'});
  g+='<text x="'+((L+W-R)/2)+'" y="'+(H-6)+'" text-anchor="middle" font-size="12" fill="var(--mute)">training tokens (log scale)</text><text transform="translate(12 '+((T+H-B)/2)+') rotate(-90)" text-anchor="middle" font-size="12" fill="var(--mute)">'+esc(s.bench+' ('+s.metric+')')+'</text>';
  ks.forEach(function(k){var i=keys.indexOf(k),pts=s.series[k];
    g+='<polyline fill="none" stroke="'+COL(i)+'" stroke-width="2" stroke-linejoin="round" points="'+pts.map(function(p){return X(p.tokens).toFixed(1)+','+Y(p.value).toFixed(1)}).join(' ')+'"/>';
    pts.forEach(function(p){g+='<circle cx="'+X(p.tokens).toFixed(1)+'" cy="'+Y(p.value).toFixed(1)+'" r="4.5" fill="'+COL(i)+'" stroke="var(--panel)" stroke-width="2"><title>'+esc(dname(DS,k)+' · '+num(p.tokens)+' tokens · '+p.value+' · '+p.setup)+'</title></circle>'});
    var last=pts[pts.length-1];if(ks.length<=4)g+='<text x="'+(X(last.tokens)+9)+'" y="'+(Y(last.value)+4)+'" font-size="12" fill="var(--ink)">'+esc(dname(DS,k).slice(0,18))+'</text>'});
  var tab='<table><thead><tr><th>Dataset</th><th>Tokens</th><th>Score</th><th>Setup</th></tr></thead><tbody>'+ks.map(function(k){return s.series[k].map(function(p){return '<tr><td>'+esc(dname(DS,k))+'</td><td class="num">'+num(p.tokens)+'</td><td class="num">'+p.value+'</td><td>'+esc(p.setup)+'</td></tr>'}).join('')}).join('')+'</tbody></table>';
  el.innerHTML='<div class="lg">'+ks.map(function(k){return dlink(DS,k,keys.indexOf(k))}).join('')+'</div><svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="'+esc(s.bench+' against training tokens')+'">'+g+'</svg>'+
    '<p class="tabnote">'+esc(s.paper)+(s.url?' · <a href="'+esc(s.url)+'" target="_blank" rel="noopener">paper ↗</a>':'')+' · '+(s.params?num(s.params)+' params · ':'')+'one model size and benchmark; only the token budget changes. Harness: '+esc(s.harness||'?')+'.</p><details><summary class="tabnote">Table view</summary><div class="tw">'+tab+'</div></details>';
}

/* ---- caveats ---- */
function caveats(J,DS,keys){
  var c=[],byKey={};J.entities.forEach(function(e){byKey[e.key]=e});
  keys.forEach(function(k){var e=byKey[k],n=dname(DS,k);
    if(!e.rows)c.push(['bad','<b>'+esc(n)+'</b> has no published ablation row in the registry'+(TARGET.test(n)?' (a lab target: nothing here tells us how it scores against other datasets)':'')+'.']);
    var ls=Object.keys(e.labels||{});
    if(ls.length>1)c.push(['warn','<b>'+esc(n)+'</b> lumps '+ls.length+' ablation labels ('+ls.map(function(l){return esc(l)+' '+e.labels[l]}).join(', ')+'): where several fall in one setup their scores are averaged (flagged "mean of labels"). Known cases: Dolma v1 / 1.6++ / 1.7 under one id, FineWeb2 languages under one id.'])});
  if(J.skipped_lower_is_better)c.push(['warn',J.skipped_lower_is_better+' rows with a lower-is-better metric (perplexity, rank) were left out.']);
  var tg=keys.filter(function(k){return TARGET.test(dname(DS,k))});
  tg.forEach(function(t){var others=keys.filter(function(k){return k!==t});
    var none=others.filter(function(o){var p=J.pairs.filter(function(p){return (p.a===t&&p.b===o)||(p.a===o&&p.b===t)})[0];return !p||!p.shared_setups});
    if(none.length)c.push(['bad','Lab target <b>'+esc(dname(DS,t))+'</b> shares no ablation with '+none.map(function(o){return esc(dname(DS,o))}).join(', ')+'. No published paper trains them under the same setup, so no head-to-head is possible from the registry; it needs our own proxy ablation (mop/DS_SCALE_PLAN.md).'])});
  c.push(['info','Unlinked rows: a large share of the ablation rows in the registry carry no dataset id yet (plan item 4.4), so a dataset can have more evidence than shown here. Use <span class="mono">l:&lt;label&gt;</span> ids to compare an unlinked label.']);
  c.push(['info','Scores are compared only inside one setup (paper, table, harness, model size, token budget). Different papers use different evaluation harnesses, so a win in one paper says nothing about the margin in another.']);
  return '<ul class="caveats" style="list-style:none;padding:0;margin:0">'+c.map(function(x){return '<li><div class="warn '+(x[0]==='bad'?'bad':x[0]==='info'?'info':'')+'">'+x[1]+'</div></li>'}).join('')+'</ul>';
}

/* ---- picker: type-ahead over datasets with ablations first, plus unlinked labels ---- */
function candidates(DS,rep,cur){
  var out=Object.keys(DS).map(function(id){var x=DS[id];return {key:String(x.id),name:x.name,q:(x.quality||[]).length,sub:x.kind||''}});
  var ids=D.labelIds(DS);
  (rep&&rep.ranking||[]).forEach(function(r){if(ids[r.dataset]==null)out.push({key:'l:'+r.dataset,name:r.dataset,q:r.comparisons||1,sub:'ablation label, not linked'})});
  return out.filter(function(c){return cur.indexOf(c.key)<0});
}
function wirePicker(el,DS,rep,cur){
  var inp=el.querySelector('#dc-add'),box=el.querySelector('#dc-sugg');if(!inp)return;
  var C=candidates(DS,rep,cur),sel=-1,list=[];
  function go(keys){keys.forEach(function(k){NAMES[k]=dname(DS,k)});Z.go('dcompare',keys.join(','),Z.params().params.pair?{}:{})}
  function pickIt(c){if(cur.length>=MAXD)return;go(cur.concat([c.key]))}
  function draw(){var q=inp.value.trim().toLowerCase();
    var toks=q.split(/\s+/).filter(Boolean);
    list=C.filter(function(c){return !toks.length?c.q>0:toks.every(function(t){return c.name.toLowerCase().indexOf(t)>=0})}).sort(function(a,b){return (b.q>0)-(a.q>0)||b.q-a.q}).slice(0,10);
    sel=list.length?0:-1;
    box.innerHTML=list.length?list.map(function(c,i){return '<button type="button" data-i="'+i+'"'+(i===sel?' class="on"':'')+'><span>'+esc(c.name)+'</span><span class="mut">'+(c.q?c.q+' ablation scores':'no ablation')+(c.sub?' · '+esc(c.sub):'')+'</span></button>'}).join(''):'<div style="padding:8px 10px;color:var(--mute)">No dataset matches.</div>';
    box.hidden=false;box.querySelectorAll('button').forEach(function(b){b.onmousedown=function(e){e.preventDefault();pickIt(list[+b.dataset.i])}})}
  inp.oninput=draw;inp.onfocus=draw;inp.onblur=function(){setTimeout(function(){box.hidden=true},120)};
  inp.onkeydown=function(e){
    if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();if(!list.length)return;sel=(sel+(e.key==='ArrowDown'?1:-1)+list.length)%list.length;box.querySelectorAll('button').forEach(function(b,i){b.className=i===sel?'on':''})}
    else if(e.key==='Enter'&&sel>=0&&list[sel]){e.preventDefault();pickIt(list[sel])}else if(e.key==='Escape')box.hidden=true};
  el.querySelectorAll('[data-rm]').forEach(function(b){b.onclick=function(){var k=b.dataset.rm;Z.dpick.remove(k);Z.go('dcompare',cur.filter(function(x){return x!==k}).join(','))}});
}
function pickerHtml(DS,keys,intro){
  return '<div class="chips2">'+keys.map(function(k,i){var x=DS[k];return '<div class="dchip" style="--mcol:'+COL(i)+'"><div><b>'+(x?'<a href="'+Z.link('dataset',k)+'">'+esc(x.name)+'</a>':esc(dname(DS,k)))+'</b><small>'+(x?esc(x.kind||'')+(x.size_tokens?' · '+num(x.size_tokens)+' tokens':''):'unlinked ablation label')+'</small></div><button type="button" data-rm="'+esc(k)+'" aria-label="Remove '+esc(dname(DS,k))+'">×</button></div>'}).join('')+
    (keys.length<MAXD?'<div class="addbox"><input type="search" id="dc-add" placeholder="Add a dataset (type a name)…" autocomplete="off" aria-label="Add a dataset"><div class="sugg" id="dc-sugg" hidden></div></div>':'')+'</div>'+(intro||'');
}
function suggestions(DS){
  var by=function(re,needQ){var L=Object.keys(DS).map(function(i){return DS[i]}).filter(function(x){return re.test(x.name)&&(!needQ||(x.quality||[]).length)});L.sort(function(a,b){return (b.quality||[]).length-(a.quality||[]).length});return L[0]};
  var fw=by(/^FineWeb-Edu/,1),dc=by(/^DCLM-Baseline/,1),nc=by(/^Nemotron-CC$/,1),c4=by(/^c4$/i,1),rw=by(/RefinedWeb/,1),pes=by(/^Dolma/,1),smol=by(/SmolLM-Corpus/),d3=by(/^Dolma 3 Mix/),fw2=by(/^fineweb-2$/i,1);
  var out=[];
  var add=function(t,L,d){L=L.filter(Boolean);if(L.length>=2)out.push({t:t,s:L.map(function(x){return x.id}),d:d})};
  add('FineWeb-Edu vs DCLM-Baseline',[fw,dc],'the two strongest web-text filters, trained side by side in DCLM, FineWeb and DataDecide');
  add('FineWeb-Edu vs DCLM vs Nemotron-CC',[fw,dc,nc],'three model-based quality filters');
  add('Classic web corpora: C4 vs RefinedWeb vs Dolma',[c4,rw,pes],'older rule-based filtering against newer sets');
  add('Lab targets: Dolma 3 Mix vs SmolLM-Corpus vs DCLM',[d3,smol,dc],'the data we aim to beat: expect "no shared ablation" notes');
  add('FineWeb-Edu vs SmolLM-Corpus',[fw,smol],'SmolLM-Corpus contains FineWeb-Edu');
  return out;
}

function render(el,arg,params){
  D.css();
  el.innerHTML='<div class="dc"><section class="panel detail"><div class="empty">Loading…</div></section></div>';
  var keys=String(arg||'').split(',').map(function(s){return s.trim()}).filter(function(s,i,a){return s&&a.indexOf(s)===i}).slice(0,MAXD);
  return Promise.all([Z.data.datasets(),D.report().catch(function(){return null})]).then(function(r){
    var DS=r[0],rep=r[1];keys.forEach(function(k){NAMES[k]=dname(DS,k)});Z.dtray();
    var bad=keys.filter(function(k){return k.indexOf('l:')!==0&&!DS[k]});keys=keys.filter(function(k){return bad.indexOf(k)<0});
    var intro='<p class="sec-sub">Datasets are compared only inside a <b>setup</b>: the same paper, table, harness, model size and training-token budget. Scores from different setups are never mixed. '+(bad.length?'Unknown id ignored: '+esc(bad.join(', '))+'.':'')+'</p>';
    if(keys.length<2){
      var tray=Z.dpick.list(),sg=suggestions(DS);
      el.innerHTML='<div class="dc"><section class="panel detail"><h2 class="sec">Compare datasets</h2><p class="sec-sub">Which pretraining data trains better models? Pick 2 to '+MAXD+' datasets. Use the <span class="pickbtn" style="display:inline-block">+ compare</span> button on a dataset row, or search a name below.</p>'+pickerHtml(DS,keys,intro)+
        (tray.length>=2?'<p><a href="'+Z.link('dcompare',tray.join(','))+'"><b>Compare the '+tray.length+' datasets in your tray</b></a></p>':'')+
        '<h3 class="h3">Suggested comparisons</h3><div style="display:flex;flex-direction:column;gap:8px">'+sg.map(function(s){return '<div><a href="'+Z.link('dcompare',s.s.join(','))+'"><b>'+esc(s.t)+'</b></a><div class="mut">'+esc(s.d)+'</div></div>'}).join('')+'</div><p><a href="'+Z.link('data')+'">Overview: dataset ranking, win rates and best dataset per benchmark →</a></p></section></div>';
      wirePicker(el,DS,rep,keys);return;
    }
    return fetch('api/dataset-compare?ids='+encodeURIComponent(keys.join(',')).replace(/%2C/g,',')).then(function(x){return x.json().then(function(j){if(!x.ok)throw new Error(j.error||'HTTP '+x.status);return j})}).then(function(J){
      var pairKeys=(params.pair||'').split(',');var pa=keys.indexOf(pairKeys[0])>=0?pairKeys[0]:keys[0],pb=keys.indexOf(pairKeys[1])>=0&&pairKeys[1]!==pa?pairKeys[1]:keys.filter(function(k){return k!==pa})[0];
      var sec=function(id,t,sub,body){return '<section class="panel detail" id="'+id+'"><h2 class="sec">'+t+'</h2>'+(sub?'<p class="sec-sub">'+sub+'</p>':'')+'<div class="body">'+body+'</div></section>'};
      var pairs=J.pairs.map(function(P){return verdict(P,P.a,P.b,keys.indexOf(P.a),keys.indexOf(P.b),DS)}).join('');
      var sharedAny=J.pairs.some(function(p){return p.shared_setups>0});
      var pairSel=keys.length>2?'<label class="mut">Pair: <select id="dc-pa" style="width:auto">'+keys.map(function(k){return '<option value="'+esc(k)+'"'+(k===pa?' selected':'')+'>'+esc(dname(DS,k))+'</option>'}).join('')+'</select> vs <select id="dc-pb" style="width:auto">'+keys.map(function(k){return '<option value="'+esc(k)+'"'+(k===pb?' selected':'')+'>'+esc(dname(DS,k))+'</option>'}).join('')+'</select></label>':'';
      el.innerHTML='<div class="dc">'+
        '<section class="panel detail"><h2 class="sec">Dataset comparison</h2>'+pickerHtml(DS,keys,intro)+'<h3 class="h3">Verdict <small>'+J.setups.length+' setups where at least two of these datasets are scored on the same benchmark</small></h3>'+pairs+'</section>'+
        sec('dc-h2h','Head-to-head by setup','One block per paper and setup (model size · token budget). Bars show the score difference on each benchmark on one common scale for the pair; the bar points to the dataset that is ahead.',(pairSel?'<p>'+pairSel+'</p>':'')+'<div id="dc-h2h-body">'+(sharedAny?h2h(J,pa,pb,keys.indexOf(pa),keys.indexOf(pb),DS):'<div class="empty">None of these datasets share a setup, so there is nothing to draw.</div>')+'</div>')+
        (keys.length>2?sec('dc-mx','Win-rate matrix','How often each dataset beats each other one across the setups they share.',matrixHtml(J,DS,keys)):'')+
        sec('dc-bw','Winner per benchmark','Across all shared setups of the selected datasets.',benchHtml(J,DS,keys))+
        sec('dc-spec','Specs side by side','Every value links into the Datasets list.',specRows(DS,keys))+
        sec('dc-scale','Scale: score vs training tokens','Where one paper trains a dataset at several token budgets (same model size and benchmark).',scaleHtml(J,DS,keys))+
        sec('dc-cav','Caveats','What limits these numbers.',caveats(J,DS,keys))+'</div>';
      wirePicker(el,DS,rep,keys);
      var sa=el.querySelector('#dc-pa'),sb=el.querySelector('#dc-pb');
      function pairChange(){var a=sa.value,b=sb.value;if(a===b)return;Z.setParams({pair:a+','+b});el.querySelector('#dc-h2h-body').innerHTML=h2h(J,a,b,keys.indexOf(a),keys.indexOf(b),DS)}
      if(sa){sa.onchange=pairChange;sb.onchange=pairChange}
      var sc=el.querySelector('#dc-scale'),fig=el.querySelector('#dc-scale-fig');
      if(sc){var ix=+(params.scale||0);if(!J.scale[ix])ix=0;sc.value=ix;drawScale(fig,J,DS,keys,ix);sc.onchange=function(){Z.setParams({scale:+sc.value||null});drawScale(fig,J,DS,keys,+sc.value)}}
    }).catch(function(e){el.innerHTML='<div class="dc"><section class="panel detail"><div class="empty">Could not compare: '+esc(e.message)+'</div></section></div>'});
  });
}

Z.view('dcompare',{title:'Compare datasets',nav:false,group:'datasets',render:render});
})();
