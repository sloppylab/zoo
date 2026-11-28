/* compare.js: side-by-side comparison of 2 to 6 models. Route: #/compare/<slug>,<slug>,... (?diff=0 all spec rows, ?all=1 all benchmarks) */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,num=Z.fmt.params;
var MAXM=6;

/* ---------- local helpers (candidates for core) ---------- */
function mlink(m,txt){return '<a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(txt||m.name||m.slug)+'</a>'}
function ctxFmt(n){if(n==null)return null;return n>=1e6?(n/1048576).toFixed(n%1048576===0?0:1)+'M':Math.round(n/1024)+'K'}
function fx(r){return r>=10?r.toFixed(0)+'×':r.toFixed(1)+'×'}
function usd(x){return x==null?null:'$'+(x<0.1?x.toFixed(3):x<10?x.toFixed(2):x.toFixed(1))}
function nm(m){return m.name||m.slug}
function mute(s){return '<span style="color:var(--mute)">'+s+'</span>'}
function mkScale(vals){
  var nums=[],ok=true;
  vals.forEach(function(v){if(v==null||v==='')return;if(typeof v!=='number'||!isFinite(v))ok=false;else nums.push(v)});
  if(!ok||nums.length<2)return null;
  var mx=Math.max.apply(null,nums),mn=Math.min.apply(null,nums);if(mx<=0)return null;
  var log=mn>0&&mx/mn>10;
  return {log:log,f:log?function(v){return 6+94*Math.log(v/mn)/Math.log(mx/mn)}:function(v){return Math.max(2,v/mx*100)}};
}
function barHtml(sc,v,cn){return sc&&typeof v==='number'&&isFinite(v)&&v>0?'<div class="ib" aria-hidden="true"><i style="width:'+sc.f(v).toFixed(1)+'%;background:var(--'+cn+')"></i></div>':''}
function logTag(sc){return sc&&sc.log?'<span class="logtag" title="bar lengths are log-scaled because max/min is above 10">log</span>':''}
var NA='<span style="color:var(--na)">—</span>';
function injectCss(){
  if(document.getElementById('cmp-css'))return;
  var s=document.createElement('style');s.id='cmp-css';
  s.textContent=[
  '.cmp h2.sec{font-size:17px;margin:0 0 4px}.cmp .sec-sub{color:var(--mute);margin:0 0 10px;max-width:90ch;font-size:13px}',
  '.cmp section.panel{margin-bottom:14px}',
  '.cmp .mchips{display:flex;flex-wrap:wrap;gap:8px;margin-bottom:12px}',
  '.cmp .mc{border:1px solid var(--line);background:var(--bg);border-radius:8px;padding:8px 10px;min-width:190px;border-top:3px solid var(--mcol);display:flex;gap:8px;justify-content:space-between;align-items:flex-start}',
  '.cmp .mc b{display:block;font-family:var(--font-head)}.cmp .mc small{color:var(--mute);display:block;margin:1px 0 4px}',
  '.cmp .mc button{font:inherit;border:0;background:none;color:var(--mute);cursor:pointer;font-size:18px;line-height:1;padding:0 2px}.cmp .mc button:hover{color:var(--closed)}',
  '.cmp .addbox{position:relative;min-width:220px;align-self:center}',
  '.cmp .sugg{position:absolute;top:100%;left:0;right:0;z-index:12;background:var(--panel);border:1px solid var(--line);border-radius:6px;box-shadow:0 6px 18px rgba(0,0,0,.25);max-height:280px;overflow:auto}',
  '.cmp .sugg button{display:flex;justify-content:space-between;gap:8px;width:100%;font:inherit;background:none;border:0;color:var(--ink);padding:6px 10px;cursor:pointer;text-align:left}.cmp .sugg button:hover,.cmp .sugg button.on{background:var(--soft)}',
  '.cmp .diffs{margin:0;padding-left:20px;display:flex;flex-direction:column;gap:6px}',
  '.cmp .dd{display:inline-block;width:9px;height:9px;border-radius:50%;background:var(--mcol);margin-right:5px;vertical-align:baseline}',
  '.cmp table.mt{min-width:0;table-layout:auto}.cmp table.mt th.mh{text-transform:none;letter-spacing:0;font-size:12px;border-top:3px solid var(--mcol);min-width:130px;white-space:normal}',
  '.cmp table.mt td.k{color:var(--mute);white-space:nowrap}.cmp table.mt td{font-size:13px}',
  '.cmp td.best{font-weight:700;color:var(--open);background:var(--open-bg)}.cmp td.gr{color:var(--na)}.cmp td.gr .prov{border-bottom-color:var(--na)}',
  '.cmp td small,.cmp .rs{display:block;color:var(--mute);font-size:11px;font-weight:400}.cmp td.gr small{color:var(--na)}',
  '.cmp tr.gh td{background:var(--soft);font-size:11px;letter-spacing:.05em;text-transform:uppercase;color:var(--mute);font-weight:600}',
  '.cmp tr.sum td{background:var(--soft);font-weight:600}',
  '.cmp .ctl{display:flex;gap:14px;flex-wrap:wrap;align-items:center;margin:6px 0 10px;font-size:13px}.cmp .ctl label{display:inline-flex;gap:6px;align-items:center;cursor:pointer}',
  '.cmp .archgrid{display:grid;gap:12px;grid-template-columns:repeat(auto-fit,minmax(230px,1fr))}',
  '.cmp .acard{border:1px solid var(--line);border-radius:8px;padding:10px;border-top:3px solid var(--mcol);min-width:0}',
  '.cmp .lg{margin:6px 0}.cmp .lg .t{font-size:12px;display:flex;justify-content:space-between;gap:6px}.cmp .lg .bar2{height:12px;border-radius:2px 4px 4px 2px;margin-top:2px}',
  '.cmp .dsl{margin:0;padding:0;list-style:none;font-size:13px}.cmp .dsl li{padding:2px 0;display:flex;justify-content:space-between;gap:8px}',
  '.cmp .open-c{text-align:center}',
  '.cmp .sugg-list{display:flex;flex-direction:column;gap:8px;align-items:flex-start}.cmp .sugg-list a{font-weight:600}',
  '.cmp .sticky{position:sticky;left:0;background:var(--panel)}',
  '.cmp .ib{height:5px;margin-top:4px;border-radius:3px;background:var(--soft);overflow:hidden;min-width:60px}.cmp .ib i{display:block;height:100%;border-radius:0 3px 3px 0}',
  '.cmp td.best .ib i{box-shadow:0 0 0 1px var(--open)}.cmp td.gr .ib i{opacity:.45}.cmp .bt{font-size:10px;font-weight:600;margin-left:5px;letter-spacing:.03em}',
  '.cmp .logtag{display:inline-block;font-size:9px;line-height:1;padding:2px 4px;border:1px solid var(--line);border-radius:4px;color:var(--mute);margin-left:5px;vertical-align:middle;text-transform:uppercase;letter-spacing:.04em}',
  '.cmp .leg{display:flex;flex-wrap:wrap;gap:6px 16px;margin:2px 0 10px;font-size:12px}.cmp .leg span{display:inline-flex;align-items:center;gap:6px}',
  '.cmp .ds-row{display:grid;grid-template-columns:minmax(110px,230px) minmax(160px,1fr) 78px;gap:10px;align-items:center;padding:2px 0;border-bottom:1px solid var(--soft)}',
  '.cmp .ds-row.hd{border:0;font-size:11px;color:var(--mute)}.cmp .ds-row .lb{font-size:12px;overflow-wrap:anywhere;line-height:1.25}.cmp .ds-row .lb small{display:block;color:var(--mute);font-size:11px}',
  '.cmp .ds-row .nt{font-size:11px;color:var(--mute);text-align:right;font-family:var(--font-mono)}',
  '.cmp .ds-ax{position:relative;height:24px;background:linear-gradient(90deg,var(--line) 1px,transparent 1px) 0 0/25% 100% repeat-x;border-right:1px solid var(--line)}',
  '.cmp .ds-ax:before{content:"";position:absolute;left:0;right:0;top:50%;height:1px;background:var(--line)}',
  '.cmp .ds-ticks{position:relative;height:14px}.cmp .ds-ticks span{position:absolute;transform:translateX(-50%);font-size:10px}.cmp .ds-ticks span:first-child{transform:none}.cmp .ds-ticks span:last-child{transform:translateX(-100%)}',
  '.cmp .ds-rng{position:absolute;top:50%;height:3px;margin-top:-1px;background:var(--mute);opacity:.45;border-radius:2px}',
  '.cmp .ds-dot{position:absolute;top:50%;width:11px;height:11px;margin:-5.5px 0 0 -5.5px;border-radius:50%;background:var(--mcol);box-shadow:0 0 0 2px var(--panel);box-sizing:border-box}',
  '.cmp .ds-dot.ho{background:var(--panel);border:2px solid var(--mcol);box-shadow:none}.cmp .ds-dot:hover,.cmp .ds-dot:focus{outline:2px solid var(--ink);outline-offset:1px;z-index:3}',
  '.cmp .wins{display:grid;grid-template-columns:minmax(110px,230px) 1fr 40px;gap:6px 10px;align-items:center;font-size:13px;margin-bottom:6px}',
  '.cmp .wins .tr{height:12px;background:var(--soft);border-radius:0 4px 4px 0}.cmp .wins .tr i{display:block;height:100%;border-radius:0 4px 4px 0;background:var(--mcol)}',
  '.cmp details.full{margin-top:14px}.cmp details.full summary{cursor:pointer;color:var(--mute);margin-bottom:8px}',
  '.cmp table.spec td{padding-top:6px;padding-bottom:6px;vertical-align:top}.cmp .stk{display:flex;height:12px;border-radius:2px 5px 5px 2px;overflow:hidden;gap:2px;min-width:110px}.cmp .stk .seg{display:block;height:100%;min-width:3px}.cmp .stk .seg:hover{filter:brightness(1.2);outline:1px solid var(--ink)}',
  '.cmp .lgd{display:flex;flex-wrap:wrap;gap:2px 8px;margin-top:4px;font-size:10px;font-weight:400;white-space:normal}.cmp .lgd span{display:inline-flex;align-items:center;gap:3px}.cmp .lgd i{width:8px;height:8px;border-radius:2px;display:inline-block}',
  '.cmp .ds-g{margin:10px 0 2px;font-size:11px;letter-spacing:.05em;text-transform:uppercase;color:var(--mute);font-weight:600;border-bottom:1px solid var(--line)}',
  '.cmp table.hm td.hc{text-align:center;font-family:var(--font-mono);font-size:12px;min-width:80px}.cmp table.hm td.hb{font-weight:700;box-shadow:inset 0 0 0 1px var(--ink)}.cmp table.hm td.hd2{color:var(--accent-ink)}.cmp table.hm td.gr{background:transparent}',
  '.cmp .hm-key{display:flex;align-items:center;gap:8px;font-size:11px;color:var(--mute);margin:6px 0 4px}.cmp .hm-key i{width:120px;height:8px;border-radius:4px;background:linear-gradient(90deg,color-mix(in srgb,var(--accent) 8%,var(--panel)),var(--accent))}',
  '.cmp .pq2{display:flex;flex-wrap:wrap;gap:10px 28px;align-items:baseline;font-size:14px}.cmp .pq2 b{font-family:var(--font-head)}',
  '.cmp .lg2{display:inline-block;width:10px;height:10px;border-radius:50%;background:var(--mcol)}'
  ].join('\n');
  document.head.appendChild(s);
}

/* ---------- data accessors ---------- */
function P(m,key){var r=null;for(var i=0;i<m.params.length;i++){var p=m.params[i];if(p.key===key){if(!p.stage)return p.val;if(r==null)r=p.val}}return r}
function nLayers(m){var n=m.layers.reduce(function(a,l){return a+(l.n||0)},0);if(n)return n;var v=P(m,'num_layers');return typeof v==='number'?v:null}
function maxLayer(m,k){var v=null;m.layers.forEach(function(l){if(l[k]!=null&&(v==null||l[k]>v))v=l[k]});return v}
function blockMix(m){
  if(!m.layers.length)return null;var o={};
  m.layers.forEach(function(l){var k=l.block_type+(l.attention_scope&&l.attention_scope!=='global'?' ('+l.attention_scope+')':'');o[k]=(o[k]||0)+l.n});
  return Object.keys(o).map(function(k){return o[k]+' '+k}).join(', ');
}
function isMoe(m){var e=maxLayer(m,'experts');return e!=null&&e>1}
function price(a,kind){var best=null;a.prices.forEach(function(p){if(p.token_kind!==kind||p.usd_per_mtok==null)return;if(p.time_window!=='any'&&best!=null)return;if(best==null||p.usd_per_mtok<best)best=p.usd_per_mtok});return best}
function isBatch(a){return /batch/i.test(a.provider||'')||/batch/i.test(a.api_model_id||'')}  /* no batch flag in the data: batch tiers are told apart by name */
function listed(m){return m.api.filter(function(a){return !isBatch(a)})}
function median(v){v=v.filter(function(x){return x!=null}).sort(function(a,b){return a-b});var n=v.length;return n?(n%2?v[(n-1)/2]:(v[n/2-1]+v[n/2])/2):null}
function cheapest(m){
  var b=null;
  listed(m).forEach(function(a){var o=price(a,'output'),i=price(a,'input');if(o==null&&i==null)return;if(!b||(o!=null&&(b.o==null||o<b.o))||(o===b.o&&i!=null&&(b.i==null||i<b.i)))b={o:o,i:i,c:price(a,'cached_input'),prov:a.provider,fp:a.is_first_party,url:a.source_url,asof:a.as_of}});
  return b?(b.n=listed(m).length,b):null;
}
function trainDs(m){return m.ds.filter(function(d){return d.role!=='eval'&&d.role!=='referenced'})}
function modelColors(ms){return ms.map(function(m,i){return 'c'+(i%8+1)})}

/* ---------- benchmark matching ---------- */
var TIER={A:0,B:1,C:2};
function cfg(e){return [e.eff||'',e.harness||'',e.shot==null?'':e.shot,e.metric||''].join('|')}
function better(a,b){ /* prefer independent tier, then non-mirror */
  var ta=TIER[a.tier]==null?3:TIER[a.tier],tb=TIER[b.tier]==null?3:TIER[b.tier];
  if(ta!==tb)return ta<tb;if(!!a.mir!==!!b.mir)return !a.mir;return false;
}
function pickBest(list){var b=list[0];list.forEach(function(e){if(better(e,b))b=e});return b}
function sameProto(a,b){return Z.comparable(a,b)&&(a.metric||'')===(b.metric||'')}
function why(a,b){
  var r=[];if((a.eff||'')!==(b.eff||''))r.push('effort '+(a.eff||'n/a')+' vs '+(b.eff||'n/a'));
  if((a.harness||'')!==(b.harness||''))r.push('harness "'+(a.harness||'n/a')+'" vs "'+(b.harness||'n/a')+'"');
  if(String(a.shot==null?'':a.shot)!==String(b.shot==null?'':b.shot))r.push('shots '+(a.shot==null?'n/a':a.shot)+' vs '+(b.shot==null?'n/a':b.shot));
  if((a.metric||'')!==(b.metric||''))r.push('metric "'+(a.metric||'n/a')+'" vs "'+(b.metric||'n/a')+'"');
  return r.join('; ')||'different protocol';
}
function kindTag(e){return e.kind==='self_reported'?'self-reported':e.kind==='independent_run'?'independent run':e.kind==='leaderboard'?'leaderboard':e.kind==='third_party_paper'?'third-party paper':e.kind==='human_preference'?'human preference':(e.kind||'')}
/* rows: [{bench, subset, cat, cells:[{ev, cmp:bool, why, n, lo, hi}|null], ncmp, win:[idx]}] */
function buildBench(ms){
  var map={};
  ms.forEach(function(m,mi){m.evals.forEach(function(e){
    if(e.v==null)return;
    var k=e.bench+'\u0001'+(e.subset||''),r=map[k]||(map[k]={bench:e.bench,subset:e.subset||'',cat:e.cat||null,per:ms.map(function(){return []})});
    if(!r.cat&&e.cat)r.cat=e.cat;r.per[mi].push(e);
  })});
  var rows=[];
  Object.keys(map).forEach(function(k){
    var r=map[k],groups={};
    r.per.forEach(function(L,mi){L.forEach(function(e){var c=cfg(e),g=groups[c]||(groups[c]=new Set());g.add(mi)})});
    /* the protocol shared by most models; ties go to the one with the most independent evidence */
    var bestC=null,bestN=-1;
    Object.keys(groups).sort().forEach(function(c){var n=groups[c].size;if(n>bestN){bestN=n;bestC=c}});
    var ref=null;
    var cells=r.per.map(function(L,mi){
      if(!L.length)return null;
      var inC=L.filter(function(e){return cfg(e)===bestC});
      if(inC.length){var e=pickBest(inC);ref=ref||e;
        var vs=inC.map(function(x){return x.v});return {ev:e,cmp:true,n:inC.length,lo:Math.min.apply(null,vs),hi:Math.max.apply(null,vs),srcs:inC}}
      return {ev:pickBest(L),cmp:false,n:L.length};
    });
    cells.forEach(function(c){if(c&&!c.cmp&&ref){c.why=why(c.ev,ref)}});
    var cm=[];cells.forEach(function(c,i){if(c&&c.cmp)cm.push(i)});
    r.cells=cells;r.ncmp=cm.length;r.have=cells.filter(Boolean).length;
    r.win=[];
    if(cm.length>=2){var mx=Math.max.apply(null,cm.map(function(i){return cells[i].ev.v}));cm.forEach(function(i){if(cells[i].ev.v===mx)r.win.push(i)});if(r.win.length===cm.length)r.win=[]  /* all tied: no winner */}
    rows.push(r);
  });
  return rows;
}

/* ---------- the "what differs" sentences ---------- */
function diffs(ms,rows){
  var out=[],n=ms.length;
  function dot(m){return '<span class="dd" style="--mcol:'+m.col+'"></span><b>'+esc(nm(m))+'</b>'}
  /* size */
  var sz=ms.filter(function(m){return m.ptot});
  if(sz.length>=2){
    var big=sz.slice().sort(function(a,b){return b.ptot-a.ptot})[0],sm=sz.slice().sort(function(a,b){return a.ptot-b.ptot})[0];
    if(big.ptot/sm.ptot>=1.15){
      var s=dot(big)+' has '+fx(big.ptot/sm.ptot)+' the total parameters of '+dot(sm)+' ('+num(big.ptot)+' vs '+num(sm.ptot)+')';
      if(big.active&&sm.active){var r=big.active/sm.active;s+=' but '+(Math.abs(r-1)<.1?'about the same active parameters':fx(r)+' the active parameters')+' ('+num(big.active)+' vs '+num(sm.active)+')'}
      out.push(s);
    }
  }
  ms.forEach(function(m){if(m.ptot&&m.active&&m.active/m.ptot<.5&&out.length<7)out.push(dot(m)+' is sparse: it activates '+(m.active/m.ptot*100).toFixed(m.active/m.ptot<.1?1:0)+'% of its '+num(m.ptot)+' parameters per token'+(isMoe(m)?' ('+maxLayer(m,'experts')+' experts'+(maxLayer(m,'topk')!=null?', top-'+maxLayer(m,'topk'):'')+')':''))});
  /* openness */
  var by={};ms.forEach(function(m){(by[Z.cls(m).t]=by[Z.cls(m).t]||[]).push(m)});
  var ks=Object.keys(by);
  if(ks.length>1){
    var fo=ms.filter(function(m){return m.cls==='fully_open'});
    if(fo.length&&fo.length<n){
      var rest=ms.filter(function(m){return m.cls!=='fully_open'}),bl={};
      rest.forEach(function(m){if(m.blockers)m.blockers.split(',').forEach(function(b){bl[b]=(bl[b]||0)+1})});
      var top=Object.keys(bl).sort(function(a,b){return bl[b]-bl[a]}).slice(0,3).map(function(x){return x.replace(/_/g,' ')});
      out.push(fo.map(dot).join(', ')+(fo.length>1?' are fully open':' is fully open')+'; '+rest.map(dot).join(', ')+(rest.length>1?' are not':' is not')+(top.length?' (most common blockers: '+esc(top.join(', '))+')':''));
    }else out.push(ks.map(function(k){return by[k].map(dot).join(', ')+': '+esc(k)}).join('; '));
  }else if(n>1)out.push('All '+n+' models are classed '+esc(ks[0])+'.');
  /* benchmarks */
  out.push('<span id="h2-sent">Benchmark head-to-head: loading…</span>'); /* filled by ZH2H from /api/compare */
  /* cost */
  var pr=ms.map(function(m){var c=cheapest(m);return c&&c.o!=null?{m:m,o:c.o}:null}).filter(Boolean);
  if(pr.length>=2){pr.sort(function(a,b){return a.o-b.o});var lo=pr[0],hi=pr[pr.length-1];
    if(lo.o>0&&hi.o/lo.o>=1.2)out.push(dot(hi.m)+' costs '+fx(hi.o/lo.o)+' more per 1M output tokens than '+dot(lo.m)+' ('+usd(hi.o)+' vs '+usd(lo.o)+', cheapest listed provider each)')}
  else if(pr.length===1&&n>1)out.push('Only '+dot(pr[0].m)+' has a listed API price; the others have none in the registry.');
  /* context */
  var cx=ms.filter(function(m){return m.ctx});
  if(cx.length>=2){var a=cx.slice().sort(function(a,b){return b.ctx-a.ctx});if(a[0].ctx/a[a.length-1].ctx>=2)out.push(dot(a[0])+' has '+fx(a[0].ctx/a[a.length-1].ctx)+' the context window of '+dot(a[a.length-1])+' ('+ctxFmt(a[0].ctx)+' vs '+ctxFmt(a[a.length-1].ctx)+')')}
  /* data */
  var nod=ms.filter(function(m){return !trainDs(m).length}),yes=ms.filter(function(m){return trainDs(m).length});
  if(nod.length&&yes.length)out.push(nod.map(dot).join(', ')+(nod.length>1?' publish':' publishes')+' no training datasets; '+yes.map(function(m){return dot(m)+' lists '+trainDs(m).length}).join(', '));
  /* age */
  var dated=ms.filter(function(m){return m.rel}).sort(function(a,b){return a.rel.localeCompare(b.rel)});
  if(dated.length>=2){var o=dated[0],nw=dated[dated.length-1],mo=(new Date(nw.rel)-new Date(o.rel))/2629800000;if(mo>=3)out.push(dot(nw)+' was released '+Math.round(mo)+' months after '+dot(o)+' ('+Z.fmt.date(nw.rel)+' vs '+Z.fmt.date(o.rel)+')')}
  return out.slice(0,6);
}

/* ---------- sections ---------- */
function head(ms,msAll){
  var h='<div class="mchips">'+ms.map(function(m){var c=Z.cls(m);
    return '<div class="mc" style="--mcol:var(--'+m.cn+')"><div><b>'+mlink(m)+'</b><small>'+esc(m.org||'')+' · '+esc(Z.fmt.date(m.rel))+'</small><span class="pill '+c.c+'" title="'+esc(c.d)+'">'+esc(c.t)+'</span></div><button type="button" data-rm="'+esc(m.slug)+'" title="Remove from comparison" aria-label="Remove '+esc(nm(m))+'">×</button></div>'}).join('')+
    (ms.length<MAXM?'<div class="addbox"><input type="search" id="cmp-add" placeholder="Add a model (type a name)…" autocomplete="off" aria-label="Add a model"><div class="sugg" id="cmp-sugg" hidden></div></div>':'<span style="color:var(--mute);align-self:center">Maximum of '+MAXM+' models.</span>')+'</div>';
  return h;
}

var DIFFSKIP={num_layers:1};
var FA=Z.facet,DSMAP={};
function pn(m,k){var v=P(m,k);v=v==null?null:+v;return v!=null&&isFinite(v)?v:null}
function ps(m,k){var v=P(m,k);return v==null?null:String(v)}
function ft(m){return FA.feat(m)}
function bytesFmt(x){return x>=1e12?(x/1e12).toFixed(2)+' TB':x>=1e9?(x/1e9).toFixed(x>=1e11?0:1)+' GB':x>=1e6?(x/1e6).toFixed(0)+' MB':x>=1e3?(x/1e3).toFixed(1)+' KB':x+' B'}
function chipSpan(t){return '<span class="vchip">'+esc(t)+'</span>'}
function ciT(m){var t=null,b=null;m.comp.forEach(function(c){if(c.training_tokens&&(t==null||c.training_tokens>t)){t=c.training_tokens;b=c.basis}});return b}
/* stacked bar: parts [{v,col,t}] -> html (shares of the sum) */
function stackHtml(parts,sumTxt,sumLink,sfield){
  var tot=parts.reduce(function(a,p){return a+p.v},0);if(!(tot>0))return null;
  return '<div class="stk" role="img" aria-label="'+esc(parts.map(function(p){return p.t+' '+Math.round(p.v/tot*100)+'%'}).join(', '))+'">'+parts.filter(function(p){return p.v>0}).map(function(p){return '<a class="seg" href="'+esc(FA.href(sfield,p.link))+'" style="width:'+(p.v/tot*100).toFixed(2)+'%;background:var(--'+p.col+')" title="'+esc(p.t+': '+(p.v/tot*100).toFixed(1)+'%'+(p.n?' ('+p.n+')':'')+' - show models with this')+'"></a>'}).join('')+'</div>'+(sumTxt?'<small>'+(sumLink||esc(sumTxt))+'</small>':'')}
function blockKey(l){return l.block_type+(l.attention_scope&&l.attention_scope!=='global'?' ('+l.attention_scope+')':'')+(l.ffn_type==='moe'?' + MoE':'')}
function specRows(ms){
  var R=[],G='';
  function grp(g){G=g}
  /* kind: num | chips | text | html.  field: facet key making the value a link. */
  function add(k,get,o){o=o||{};R.push(Object.assign({k:k,grp:G,vals:ms.map(get)},o))}
  /* ---- Size ---- */
  grp('Size');
  add('Total parameters',function(m){return m.ptot},{kind:'num',fmt:num,ratio:1,field:'params'});
  add('Active parameters per token',function(m){return m.active},{kind:'num',fmt:num,ratio:1,field:'active'});
  add('Active share',function(m){return m.ptot&&m.active?m.active/m.ptot*100:null},{kind:'num',fmt:function(x){return x.toFixed(x<10?1:0)+'%'},field:'share'});
  add('Hidden size',function(m){return ft(m).hidden},{kind:'num',field:'hidden'});
  add('Layers',function(m){return ft(m).layers},{kind:'num',field:'layers'});
  add('Multimodal',function(m){return m.facts&&m.facts.is_multimodal!=null?(m.facts.is_multimodal?'yes':'no'):null},{kind:'chips',field:'mm'});
  /* ---- Attention ---- */
  grp('Attention');
  add('Attention type',function(m){var a=ft(m).attn;return a.length?a:null},{kind:'chips',field:'attn'});
  add('Query heads',function(m){return ft(m).heads},{kind:'num',field:'heads'});
  add('KV heads',function(m){return ft(m).kvheads},{kind:'num',field:'kvheads'});
  add('Head dimension',function(m){return ft(m).headdim},{kind:'num',field:'headdim'});
  add('KV heads × head dim',function(m){var f=ft(m);return f.kvheads!=null&&f.headdim!=null?f.kvheads+' × '+f.headdim:null},{kind:'html',h:function(m){var f=ft(m);return FA.a('kvheads',f.kvheads)+' × '+FA.a('headdim',f.headdim)}});
  add('KV LoRA rank (MLA)',function(m){return pn(m,'kv_lora_rank')},{kind:'num',pkey:'kv_lora_rank'});
  add('Query LoRA rank',function(m){return pn(m,'q_lora_rank')},{kind:'num',pkey:'q_lora_rank'});
  add('Sliding window',function(m){return ft(m).window},{kind:'num',fmt:function(x){return x>=1024?ctxFmt(x):String(x)},field:'window'});
  add('Full-attention every N layers',function(m){return pn(m,'full_attention_interval')},{kind:'num',pkey:'full_attention_interval'});
  add('Sparse attention top-k',function(m){return pn(m,'sparse_attn_topk')},{kind:'num',pkey:'sparse_attn_topk'});
  add('Linear-attention heads (K / V)',function(m){var k=pn(m,'linear_num_key_heads'),v=pn(m,'linear_num_value_heads');return k!=null?k+' / '+v:null},{kind:'html',h:function(m){return FA.pa('linear_num_key_heads',pn(m,'linear_num_key_heads'))+' / '+FA.pa('linear_num_value_heads',pn(m,'linear_num_value_heads'))}});
  add('Attention output gate',function(m){var v=pn(m,'attn_output_gate');return v==null?null:v?'yes':'no'},{kind:'html',h:function(m){var v=pn(m,'attn_output_gate');return FA.pa('attn_output_gate',v,v?'yes':'no')}});
  /* ---- Layers & blocks ---- */
  grp('Layers & blocks');
  add('Block types',function(m){var b=ft(m).block;return b.length?b:null},{kind:'chips',field:'block'});
  add('Block mix',function(m){return m.layers.length?blockMix(m):null},{kind:'stack',stack:function(m,colOf){var o={};m.layers.forEach(function(l){var k=blockKey(l);o[k]=(o[k]||0)+l.n});return Object.keys(o).map(function(k){var l=m.layers.filter(function(x){return blockKey(x)===k})[0];return {v:o[k],col:colOf(k),t:k,n:o[k]+' layers',link:l.block_type==='attention'&&l.attention_scope==='sliding'?'sliding attention':l.block_type}})},sfield:'block',sumLink:function(m){return FA.a('layers',nLayers(m),nLayers(m)+' layers')},colKey:function(m){return m.layers.map(blockKey)},sum:function(m){return nLayers(m)+' layers'}});
  add('FFN type',function(m){var a=ft(m).ffn;return a.length?a:null},{kind:'chips',field:'ffn'});
  add('Activation',function(m){var a=ft(m).act;return a.length?a:null},{kind:'chips',field:'act'});
  add('Dense layers before MoE',function(m){return pn(m,'first_k_dense_layers')},{kind:'num',pkey:'first_k_dense_layers'});
  add('Multi-token prediction layers',function(m){return ft(m).mtp},{kind:'num',field:'mtp'});
  /* ---- MoE ---- */
  grp('Mixture of experts');
  add('MoE',function(m){var a=ft(m).moe;return a.length?a:null},{kind:'chips',field:'moe'});
  add('Routed experts',function(m){return ft(m).experts},{kind:'num',field:'experts'});
  add('Experts per token (top-k)',function(m){return ft(m).topk},{kind:'num',field:'topk'});
  add('Shared experts',function(m){return ft(m).shared},{kind:'num',field:'shared'});
  add('Expert FFN size',function(m){return pn(m,'moe_intermediate_size')},{kind:'num',pkey:'moe_intermediate_size'});
  add('Expert groups',function(m){return pn(m,'n_expert_groups')},{kind:'num',pkey:'n_expert_groups'});
  add('Router scoring',function(m){var a=ft(m).router;return a.length?a:null},{kind:'chips',field:'router'});
  add('Load balancing',function(m){return ps(m,'load_balancing')},{kind:'chips',pkey:'load_balancing'});
  /* ---- Context, position, memory ---- */
  grp('Context, position & memory');
  add('Context window',function(m){return m.ctx},{kind:'num',fmt:ctxFmt,best:'max',field:'ctx'});
  add('Position encoding',function(m){var a=ft(m).pos;return a.length?a:null},{kind:'chips',field:'pos'});
  add('RoPE base (theta)',function(m){return pn(m,'rope_theta')},{kind:'num',fmt:function(x){return num(x)},pkey:'rope_theta'});
  add('KV cache per token',function(m){return ft(m).kvbytes},{kind:'num',fmt:bytesFmt,best:'min',field:'kvbytes'});
  add('Recurrent state per sequence',function(m){return pn(m,'state_bytes_per_sequence')},{kind:'num',fmt:bytesFmt,pkey:'state_bytes_per_sequence'});
  /* ---- Tokenizer & embeddings ---- */
  grp('Tokenizer & embeddings');
  add('Vocabulary size',function(m){return ft(m).vocab},{kind:'num',fmt:function(x){return x.toLocaleString('en-US')},field:'vocab'});
  add('Embeddings',function(m){var a=ft(m).tie;return a.length?a:null},{kind:'chips',field:'tie'});
  add('Embedding + LM head share',function(m){var t=0,e=0;m.brk.forEach(function(b){t+=b.params_logical||0;if(b.component==='embed_in'||b.component==='lm_head')e+=b.params_logical||0});return t&&e?e/t*100:null},{kind:'num',fmt:function(x){return x.toFixed(x<10?1:0)+'%'},field:'embshare'});
  /* ---- Engram ---- */
  if(ms.some(function(m){return FA.eng(m).has})){
    grp('Memory: Engram (n-gram lookup)');
    add('Engram',function(m){return FA.eng(m).has?'yes':'no'},{kind:'chips',field:'engram'});
    add('Engram layers',function(m){var a=FA.eng(m).layers;return a.length?a.map(String):null},{kind:'chips',field:'englayer',lab:function(v){return 'layer '+v}});
    add('Max n-gram',function(m){return FA.eng(m).ngram},{kind:'num',field:'engngram'});
    add('Engram heads',function(m){return FA.eng(m).heads},{kind:'num',field:'engheads'});
    add('Hash vocabulary',function(m){return FA.eng(m).hash},{kind:'num',fmt:function(x){return x.toLocaleString('en-US')},field:'enghash'});
    add('Table dimension',function(m){return FA.eng(m).dim},{kind:'num',field:'engdim'});
    add('Compressed vocabulary',function(m){return FA.eng(m).cvocab},{kind:'num',fmt:function(x){return x.toLocaleString('en-US')},field:'engcvocab'});
    add('Lookup-table parameters',function(m){return FA.eng(m).tbl},{kind:'num',fmt:num,field:'engparams',note:'looked up per token, not counted in active params'});
    add('Share of total parameters',function(m){return FA.eng(m).share},{kind:'num',fmt:function(x){return x.toFixed(x<10?1:0)+'%'},field:'engshare',bar100:1});
  }
  /* ---- Parameter breakdown ---- */
  grp('Where the parameters live');
  add('By component',function(m){return m.brk.length?m.brk.length:null},{kind:'stack',stack:function(m,colOf){return m.brk.filter(function(b){return b.params_logical>0}).map(function(b){return {v:b.params_logical,col:colOf(b.component),t:FA.compLabel(b.component),n:num(b.params_logical),link:b.component}})},sfield:'comp',colKey:function(m){return m.brk.map(function(b){return b.component})},weigh:function(m){return m.brk.map(function(b){return [b.component,b.params_logical||0]})},sum:function(m){return m.brk.length+' components'},label:function(k){return FA.compLabel(k)}});
  /* ---- Precision & checkpoint ---- */
  grp('Precision & checkpoint');
  add('Precision',function(m){var a=ft(m).prec;return a.length?a:null},{kind:'chips',field:'prec'});
  add('Checkpoint size',function(m){var t=0;m.arts.forEach(function(a){if(a.total_size_bytes)t+=a.total_size_bytes});return t||null},{kind:'num',fmt:bytesFmt,ratio:1,field:'ckpt'});
  add('Weight format',function(m){var a=uniq(m.arts.map(function(x){return x.format}));return a.length?a:null},{kind:'chips',field:'wfmt'});
  add('Shards',function(m){var t=0;m.arts.forEach(function(a){t+=a.shard_count||0});return t||null},{kind:'num',field:'shards'});
  /* ---- Training ---- */
  grp('Training');
  add('Training tokens',function(m){return ft(m).tokens},{kind:'num',fmt:num,field:'tokens',sub:function(m){var b=ciT(m);return b&&b!=='reported'?b:''}});
  add('Training compute',function(m){return ft(m).flop},{kind:'num',fmt:function(x){return Z.sciText(x,1)+' FLOP'},html:function(x){return Z.sci(x,1)+' FLOP'},field:'flop'});
  add('Tokens per active parameter',function(m){var t=ft(m).tokens,a=m.active||m.ptot;return t&&a?t/a:null},{kind:'num',fmt:function(x){return Math.round(x).toLocaleString('en-US')},field:'tpp'});
  add('Training stages recorded',function(m){return m.stages.length||null},{kind:'num',field:'stages'});
  add('Training datasets',function(m){var t=trainDs(m);return t.length?t:null},{kind:'ds'});
  /* ---- License & openness ---- */
  grp('License & openness');
  add('Openness',function(m){return m.cls},{kind:'chips',field:'cls',best:'open',lab:function(v){return (Z.CLS[v]||[v])[0]}});
  add('License',function(m){return m.lic},{kind:'chips',field:'lic'});
  add('License kind',function(m){return m.lic_kind},{kind:'chips',field:'lick'});
  add('Access',function(m){return m.access},{kind:'chips',field:'access',lab:Z.lab});
  add('Organization',function(m){return m.org?m.org.split(/[(\/,]/)[0].trim():null},{kind:'chips',field:'org'});
  add('Architecture class',function(m){return m.facts&&m.facts.architecture_class},{kind:'chips',field:'class'});
  add('Paradigm',function(m){return m.facts&&m.facts.paradigm},{kind:'chips',field:'paradigm'});
  add('Model type',function(m){return m.facts&&m.facts.model_type},{kind:'chips',field:'mtype'});
  /* ---- Release ---- */
  grp('Release');
  add('Release date',function(m){return m.rel?Z.fmt.date(m.rel):null},{kind:'text',best:'max',field:'rel'});
  /* every other config key present for at least one model */
  var cnt={};ms.forEach(function(m){var seen={};m.params.forEach(function(p){if(!seen[p.key]){seen[p.key]=1;cnt[p.key]=(cnt[p.key]||0)+1}})});
  var shown={};R.forEach(function(r){shown[r.k]=1});
  var USED={vocab_size:1,num_experts:1,num_experts_per_tok:1,sliding_window:1,hidden_size:1,num_attention_heads:1,num_key_value_heads:1,head_dim:1,kv_lora_rank:1,q_lora_rank:1,full_attention_interval:1,sparse_attn_topk:1,linear_num_key_heads:1,linear_num_value_heads:1,attn_output_gate:1,first_k_dense_layers:1,num_nextn_predict_layers:1,num_shared_experts:1,moe_intermediate_size:1,n_expert_groups:1,router_scoring:1,load_balancing:1,rope_theta:1,kv_cache_bytes_per_token:1,state_bytes_per_sequence:1,rope_scaling:1,mrope_section:1,partial_rotary_factor:1,activation:1,weights_dtype:1,quant_method:1,expert_dtype:1,layer_types:1,kv_compress_ratios:1,sparse_attn_index_layers:1,kv_shared_source_layers:1,intermediate_size:0,lookup_max_ngram:1,lookup_heads:1,lookup_hash_vocab:1,lookup_table_dim:1,lookup_compressed_vocab:1,lookup_table_layers:1};
  G=MORE_KEYS;
  /* the long tail follows the spec catalogue (seeds/spec_fields.csv): group order, then field order, with the group title as a sub-heading */
  var SG={},STITLE={};(Z.SPECG||[]).forEach(function(g,i){SG[g.group]=i;STITLE[g.group]=g.title});
  function spos(k){var x=Z.SPEC&&Z.SPEC[k];return x&&SG[x.group]!=null?[SG[x.group],+x.ord]:[99,0]}
  Object.keys(cnt).sort(function(a,b){var x=spos(a),y=spos(b);return x[0]-y[0]||x[1]-y[1]||(a<b?-1:1)}).forEach(function(k){
    if(DIFFSKIP[k]===1||USED[k]===1)return;
    add(Z.keyLabel(k).t,function(m){var v=P(m,k);return v===undefined||v===null?null:v},{cg:Z.SPEC&&Z.SPEC[k]&&STITLE[Z.SPEC[k].group]||'Other configuration',kind:'text',pkey:k,rawkey:k,fmt:function(x){var f=Z.val(x,k);return f?f.text:String(x)}});
  });
  R.forEach(function(r){
    r.sig=r.vals.map(function(v){return v==null||v===''?null:r.kind==='ds'?v.map(function(d){return d.dataset_id}).sort().join(','):JSON.stringify(v)});
    var pres=r.sig.filter(function(x){return x!=null});
    r.differs=pres.length>0&&(new Set(pres).size>1||pres.length<r.vals.length);
    r.any=pres.length>0;
  });
  return R.filter(function(r){return r.any});
}
function uniq(a){var s={},o=[];a.forEach(function(x){if(x!=null&&x!==''&&!s[x]){s[x]=1;o.push(x)}});return o}
function stackColors(ms,r){
  var tot={};ms.forEach(function(m){(r.weigh?r.weigh(m):r.colKey(m).map(function(k){return [k,1]})).forEach(function(p){tot[p[0]]=(tot[p[0]]||0)+p[1]})});
  var order=Object.keys(tot).sort(function(a,b){return tot[b]-tot[a]}),col={};
  order.forEach(function(k,i){col[k]=i<7?'c'+(i+1):'c8'});
  return {col:function(k){return col[k]||'c8'},order:order,lab:r.label||function(k){return Z.lab(k)}};
}
function cellHtml(r,v,i,ms,m,sc,sub,ctx){
  var inner='';
  if(r.kind==='chips'){var arr=Array.isArray(v)?v:[v];inner=arr.map(function(x){var t=r.lab?r.lab(x):Z.lab(String(x));return r.field?FA.chip(r.field,x,t):r.pkey?FA.pa(r.pkey,x,t,1):chipSpan(t)}).join('')}
  else if(r.kind==='html')inner=r.h(m);
  else if(r.kind==='num'){var t=r.fmt?r.fmt(v):String(v);if(r.html)t=r.html(v);inner=(r.field?FA.a(r.field,v,t,r.html?{html:true,title:'Show models with this training compute (within a factor of 2)'}:null):r.pkey?FA.pa(r.pkey,v,t):esc(t))+(sub||'')+barHtml(sc,v,ms[i].cn)}
  else if(r.kind==='ds'){var shown=v.slice(0,6);inner='<span class="dsc">'+shown.map(function(d){var x=DSMAP[d.dataset_id]||{};return '<a class="fl vchip" href="'+esc(FA.href('dataset',d.dataset_id))+'" title="Models trained on '+esc(x.name||'')+' ('+esc(d.role)+')">'+esc(x.name||'#'+d.dataset_id)+'</a>'}).join('')+(v.length>6?'<small>+ '+(v.length-6)+' more: <a class="fl" href="'+Z.link('model',m.slug+'/data')+'">all '+v.length+'</a></small>':'')+'</span>'}
  else if(r.kind==='stack'){inner=stackHtml(r.stack(m,ctx.col),r.sum(m),r.sumLink?r.sumLink(m):null,r.sfield)||esc(String(v))}
  else{var tt=r.fmt?r.fmt(v):String(v);inner=r.field?FA.a(r.field,v,tt):r.pkey?FA.pa(r.pkey,v,tt):esc(tt)}
  return inner;
}
var MORE_KEYS='More configuration keys (present for at least one of these models)';
function specHtml(ms,onlyDiff){
  var R=specRows(ms),hidden=R.filter(function(r){return !r.differs}).length;
  var th='<th></th>'+ms.map(function(m){return '<th class="mh" style="--mcol:var(--'+m.cn+')">'+mlink(m)+'</th>'}).join('');
  var main=[],more=[],lastGrp=null,lastCg=null;
  R.forEach(function(r){
    if(onlyDiff&&!r.differs)return;
    var rows=r.grp===MORE_KEYS?more:main;
    if(r.grp&&r.grp!==lastGrp&&r.grp!==MORE_KEYS){rows.push('<tr class="gh"><td colspan="'+(ms.length+1)+'">'+esc(r.grp)+'</td></tr>');lastGrp=r.grp}
    else if(r.grp===MORE_KEYS&&r.cg&&r.cg!==lastCg){rows.push('<tr class="gh"><td colspan="'+(ms.length+1)+'">'+esc(r.cg)+'</td></tr>');lastCg=r.cg}
    var bi=-1;
    if(r.differs&&r.best){
      var idx=[];r.vals.forEach(function(v,i){if(v!=null)idx.push(i)});
      if(r.best==='max'||r.best==='min'){var vals=idx.map(function(i){return r.vals[i]});var t=r.best==='max'?(typeof vals[0]==='number'?Math.max.apply(null,vals):vals.slice().sort().pop()):Math.min.apply(null,vals);var w=idx.filter(function(i){return r.vals[i]===t});if(w.length===1)bi=w[0]}
      else if(r.best==='open'){var rk=['fully_open','open_science','open_weights_permissive','open_weights_restricted','open_weights_unknown_license','open_weights_noncommercial','proprietary'];var sc0=ms.map(function(m){var x=rk.indexOf(m.cls);return x<0?99:x}),mn=Math.min.apply(null,sc0);if(sc0.filter(function(x){return x===mn}).length===1)bi=sc0.indexOf(mn)}
    }
    var mn2=null;if(r.ratio){var pv=r.vals.filter(function(v){return typeof v==='number'&&v>0});if(pv.length>1)mn2=Math.min.apply(null,pv)}
    var sc=r.bar100?{log:false,f:function(v){return Math.max(2,Math.min(100,v))}}:r.kind==='num'?mkScale(r.vals):null,ctx=r.kind==='stack'?stackColors(ms,r):null;
    var keyCell='<td class="k sticky"'+(r.rawkey&&Z.KEYS[r.rawkey]?' title="'+esc(Z.KEYS[r.rawkey][1])+'"':'')+'>'+esc(r.k)+(r.rawkey&&r.rawkey!==r.k?' <code class="rk">'+esc(r.rawkey)+'</code>':'')+(sc?logTag(sc):'')+(r.note?'<div class="lgd"><span>'+esc(r.note)+'</span></div>':'')+(ctx?'<div class="lgd">'+ctx.order.slice(0,8).map(function(k,i){return '<span><i style="background:var(--'+(i<7?'c'+(i+1):'c8')+')"></i>'+esc(ctx.lab(k))+'</span>'}).join('')+'</div>':'')+'</td>';
    rows.push('<tr>'+keyCell+r.vals.map(function(v,i){
      if(v==null||v==='')return '<td class="gr">'+NA+'</td>';
      var sub=mn2&&typeof v==='number'&&Math.abs(v/mn2-1)>.02?'<small>'+fx(v/mn2)+' the smallest</small>':'';
      if(r.sub){var s2=r.sub(ms[i]);if(s2)sub+='<small>'+esc(s2)+'</small>'}
      return '<td'+(i===bi?' class="best" title="best of the compared models"':'')+'>'+cellHtml(r,v,i,ms,ms[i],sc,sub,ctx)+(i===bi?'<span class="bt">best</span>':'')+'</td>'}).join('')+'</tr>');
  });
  return '<div class="ctl"><label><input type="checkbox" id="cmp-diff"'+(onlyDiff?' checked':'')+'> only differences</label>'+mute(onlyDiff?hidden+' identical row'+(hidden===1?'':'s')+' hidden':'showing all '+R.length+' rows')+mute(' · missing values (—) are not published or not recorded; every underlined value opens the Models list filtered by it; bold green = best where "better" is defined (context, release, openness, KV cache)')+'</div>'+
    (main.length?'<div class="tw"><table class="mt spec"><thead><tr>'+th+'</tr></thead><tbody>'+main.join('')+'</tbody></table></div>':'<div class="empty">No differences in the recorded specs.</div>')+
    (more.length?'<details class="cmp-more" id="cmp-more"><summary>'+more.length+' more config key'+(more.length===1?'':'s')+' <small>present for at least one of these models</small></summary><div class="tw"><table class="mt spec"><thead><tr>'+th+'</tr></thead><tbody>'+more.join('')+'</tbody></table></div></details>':'');
}

function archHtml(ms){
  var keyCol={},ki=0,maxN=1;
  ms.forEach(function(m){m.layers.forEach(function(l){maxN=Math.max(maxN,l.n||0);var k=gkey(l);if(!(k in keyCol)){keyCol[k]='c'+(ki%8+1);ki++}})});
  function gkey(l){return l.block_type+'|'+(l.attention_scope||'')+'|'+(l.ffn_type||'')}
  var h='<div class="archgrid">'+ms.map(function(m){
    var inner;
    if(!m.layers.length)inner='<div class="empty" style="padding:10px">No layer layout recorded'+(m.access==='api_only'?' (API-only model)':'')+'.</div>';
    else{
      var stacks={};m.layers.forEach(function(l){(stacks[l.stack||'decoder']=stacks[l.stack||'decoder']||[]).push(l)});
      inner=Object.keys(stacks).map(function(s){return (Object.keys(stacks).length>1?'<div class="rs" style="margin-top:6px">'+esc(s)+' stack</div>':'')+stacks[s].map(function(l){
        var lab=esc(l.block_type)+(l.attention_scope?' · '+esc(l.attention_scope):'')+(l.win?' '+ctxFmt(l.win):'')+(l.ffn_type?' · '+esc(l.ffn_type):'')+(l.experts?' '+l.experts+' experts'+(l.topk!=null?', top-'+l.topk:''):'');
        return '<div class="lg" title="'+esc(lab.replace(/<[^>]*>/g,''))+'"><div class="t"><span>'+lab+'</span><b class="mono">×'+l.n+'</b></div><div class="bar2" style="width:'+Math.max(3,(l.n||0)/maxN*100)+'%;background:var(--'+keyCol[gkey(l)]+')"></div></div>'}).join('')}).join('')+
        '<div class="rs" style="margin-top:6px">'+nLayers(m)+' layers total; bar widths are scaled to the largest group across the compared models ('+maxN+')</div>';
    }
    return '<div class="acard" style="--mcol:var(--'+m.cn+')"><b>'+mlink(m)+'</b>'+inner+'</div>'}).join('')+'</div>';
  /* breakdown */
  var comps={},tot={};
  ms.forEach(function(m){m.brk.forEach(function(b){if(b.params_logical>0)tot[b.component]=(tot[b.component]||0)+b.params_logical})});
  var order=Object.keys(tot).sort(function(a,b){return tot[b]-tot[a]}),top=order.slice(0,7);
  var colOf={};top.forEach(function(c,i){colOf[c]='c'+(i+1)});
  var withB=ms.filter(function(m){return m.brk.length});
  h+='<h3 class="h3">Where the parameters live <small>'+withB.length+' of '+ms.length+' models have a breakdown; bar length = parameters (logical)</small></h3>';
  if(!withB.length)return h+'<div class="empty">No parameter breakdown recorded for these models.</div>';
  h+='<div id="cmp-brk"></div>';
  setTimeout(function(){
    var el=document.getElementById('cmp-brk');if(!el)return;
    var leg=top.map(function(c){return {label:FA.compLabel(c),color:colOf[c]}});if(order.length>7)leg.push({label:'other',color:'c8'});
    Z.chart.bars(el,{legend:leg,xLabel:'parameters',rows:ms.map(function(m){
      var parts=top.map(function(c){var b=m.brk.filter(function(x){return x.component===c})[0];return {v:b?b.params_logical:0,color:colOf[c],title:nm(m)+': '+FA.compLabel(c)+(b&&b.used_per_token?' ('+b.used_per_token+')':'')}});
      var oth=m.brk.filter(function(x){return top.indexOf(x.component)<0}).reduce(function(a,b){return a+(b.params_logical||0)},0);
      if(oth>0)parts.push({v:oth,color:'c8',title:nm(m)+': other components'});
      return {label:nm(m)+(m.brk.length?'':' (no data)'),parts:parts}})});
  },0);
  return h;
}


/* ---------- graphical helpers (local; candidates for charts.js) ---------- */
function legendHtml(ms){return '<div class="leg">'+ms.map(function(m){return '<span><i class="lg2" style="--mcol:var(--'+m.cn+')"></i>'+esc(nm(m))+'</span>'}).join('')+'</div>'}
/* dot strip rows: [{label(html), pts:[{i,v,ho,title}], lo, hi, note}] ; lo/hi default 0..100 */
function stripsHtml(ms,R,axisLbl){
  if(!R.length)return '';
  var ticks='<div class="ds-ticks">'+[0,25,50,75,100].map(function(t){return '<span style="left:'+t+'%">'+t+'</span>'}).join('')+'</div>';
  var h='<div class="ds-row hd"><div></div>'+ticks+'<div class="nt">'+esc(axisLbl||'')+'</div></div>';
  var lastG=null;
  R.forEach(function(r){
    if(r.group!=null&&r.group!==lastG){lastG=r.group;h+='<div class="ds-g">'+esc(String(r.group).replace(/_/g,' '))+'</div>'}
    var lo=r.lo==null?0:r.lo,hi=r.hi==null?100:r.hi,pos=function(v){return Math.max(0,Math.min(100,(v-lo)/(hi-lo)*100))};
    var vs=r.pts.filter(function(p){return !p.ho}).map(function(p){return p.v});
    var rng=vs.length>1?'<div class="ds-rng" style="left:'+pos(Math.min.apply(null,vs))+'%;width:'+(pos(Math.max.apply(null,vs))-pos(Math.min.apply(null,vs)))+'%"></div>':'';
    h+='<div class="ds-row"><div class="lb">'+r.label+'</div><div class="ds-ax">'+rng+r.pts.map(function(p){
      return '<span class="ds-dot'+(p.ho?' ho':'')+'" tabindex="0" style="left:'+pos(p.v)+'%;--mcol:var(--'+ms[p.i].cn+')" title="'+esc(p.title)+'" aria-label="'+esc(p.title)+'"></span>'}).join('')+'</div><div class="nt">'+esc(r.note||'')+'</div></div>';
  });
  return h;
}
function median(a){var b=a.slice().sort(function(x,y){return x-y}),n=b.length;return n%2?b[(n-1)/2]:(b[n/2-1]+b[n/2])/2}
function inPct(r){return r.cells.every(function(c){return !c||(c.ev.v>=0&&c.ev.v<=100)})}
function protoOf(e){return kindTag(e)+(e.eff?' · effort '+e.eff:'')+(e.harness?' · '+e.harness:'')+(e.shot!=null&&e.shot!==''?' · '+e.shot+'-shot':'')}

/* heatmap: rows = benchmarks (grouped by category), cols = models; colour = position inside the row among comparable cells (min..max) */
function heatHtml(ms,rws){
  if(!rws.length)return '';
  var R=rws.slice().sort(function(a,b){return (a.cat||'zzzz').localeCompare(b.cat||'zzzz')||a.bench.localeCompare(b.bench)}),CAP=150;
  var h='<h3 class="h3">Heatmap <small>colour = position within the row among models with a comparable result (darkest = best, lightest = worst); grey = other protocol, shown for reference; – = no result</small></h3><div class="tw"><table class="mt hm"><thead><tr><th>Benchmark</th>'+ms.map(function(m){return '<th class="mh" style="--mcol:var(--'+m.cn+')">'+mlink(m)+'</th>'}).join('')+'</tr></thead><tbody>',last='\u0000';
  R.slice(0,CAP).forEach(function(r){
    var c=r.cat||'uncategorised';
    if(c!==last){h+='<tr class="gh"><td colspan="'+(ms.length+1)+'">'+esc(c.replace(/_/g,' '))+'</td></tr>';last=c}
    var vs=[];r.cells.forEach(function(x){if(x&&x.cmp)vs.push(x.ev.v)});
    var lo=Math.min.apply(null,vs),hi=Math.max.apply(null,vs);
    h+='<tr><td class="sticky"><a href="'+Z.link('bench',r.bench)+'">'+esc(r.bench)+'</a>'+(r.subset?'<small>'+esc(r.subset)+'</small>':'')+'</td>'+r.cells.map(function(x,i){
      if(!x)return '<td class="gr hc">–</td>';
      var v=x.ev.v,txt=(Math.abs(v)>=100?v.toFixed(0):v.toFixed(1)),tip=nm(ms[i])+' · '+r.bench+': '+v+' · '+protoOf(x.ev);
      if(!x.cmp)return '<td class="gr hc" title="'+esc(tip+' (not comparable: '+(x.why||'different protocol')+')')+'">'+txt+'</td>';
      var t=hi>lo?(v-lo)/(hi-lo):.5;
      return '<td class="hc'+(t>.62?' hd2':'')+(v===hi&&hi>lo?' hb':'')+'" style="background:color-mix(in srgb,var(--accent) '+Math.round(8+t*62)+'%,var(--panel))" title="'+esc(tip)+'">'+txt+'</td>'}).join('')+'</tr>';
  });
  return h+'</tbody></table></div>'+(R.length>CAP?'<p class="rs">First '+CAP+' of '+R.length+' rows.</p>':'')+'<div class="hm-key"><span>worst</span><i></i><span>best in row</span></div>';
}

function benchSection(ms,rows,all){
  var full=rows.filter(function(r){return r.have===ms.length}),shown=all?rows:full;
  var h='<div class="ctl"><label><input type="radio" name="cmp-bf" value="common"'+(all?'':' checked')+'> only benchmarks all '+ms.length+' models have <b>('+full.length+')</b></label><label><input type="radio" name="cmp-bf" value="all"'+(all?' checked':'')+'> all benchmarks with a result <b>('+rows.length+')</b></label></div>';
  if(!shown.length)return h+'<div class="empty">'+(all?'None of these models has a benchmark result.':'No benchmark has a result for all '+ms.length+' models. Switch to "all benchmarks" to see the partial overlap.')+'</div>';
  shown=shown.slice().sort(function(a,b){return (a.cat||'zzzz').localeCompare(b.cat||'zzzz')||b.ncmp-a.ncmp||b.have-a.have||a.bench.localeCompare(b.bench)});
  var CAP=500,cut=shown.length>CAP;if(cut)shown=shown.slice(0,CAP);
  var cmpRows=rows.filter(function(r){return r.ncmp>=2&&(all||r.have===ms.length)});
  if(ms.length>2)h+=heatHtml(ms,cmpRows);
  /* dot strips */
  var sr=cmpRows.map(function(r){
    var vs=[];r.cells.forEach(function(c){if(c&&c.cmp)vs.push(c.ev.v)});
    var all2=[];r.cells.forEach(function(c){if(c)all2.push(c.ev.v)});
    var hi=Math.max.apply(null,all2),lo=Math.min.apply(null,all2);
    var spread=Math.max.apply(null,vs)-Math.min.apply(null,vs),off=hi>100||lo<0;
    return {r:r,spread:spread,off:off,lo:off?Math.min(0,lo):0,hi:off?hi*1.05:100};
  }).sort(function(a,b){return (a.r.cat||'zzzz').localeCompare(b.r.cat||'zzzz')||b.spread-a.spread||a.r.bench.localeCompare(b.r.bench)});
  var CAPS=120,more=sr.length>CAPS;
  h+='<h3 class="h3">Benchmark by benchmark <small>one dot per model, grouped by category, most separating first; filled = comparable protocol, hollow = other protocol (reference only); hover a dot for source and protocol</small></h3>'+legendHtml(ms);
  h+=sr.length?stripsHtml(ms,sr.slice(0,CAPS).map(function(x){var r=x.r;
    return {group:r.cat||'uncategorised',label:'<a href="'+Z.link('bench',r.bench)+'">'+esc(r.bench)+'</a>'+(r.subset?'<small>'+esc(r.subset)+'</small>':''),lo:x.lo,hi:x.hi,
      note:'Δ '+x.spread.toFixed(1)+(x.off?' · 0–'+Math.round(x.hi):''),
      pts:r.cells.map(function(cl,i){return cl?{i:i,v:cl.ev.v,ho:!cl.cmp,title:nm(ms[i])+' · '+r.bench+(r.subset?' ('+r.subset+')':'')+': '+cl.ev.v+(cl.cmp?'':' (NOT comparable: '+(cl.why||'different protocol')+')')+' · '+(cl.ev.src?cl.ev.src+' · ':'')+protoOf(cl.ev)}:null}).filter(Boolean)}}),'Δ pts')+(more?'<p class="rs">Showing the first '+CAPS+' of '+sr.length+' benchmarks; the full table below has all.</p>':''):'<div class="empty">No benchmark with 2+ comparable results to plot.</div>';
  /* categories */
  var cats={};
  cmpRows.forEach(function(r){if(!inPct(r))return;var c=r.cat||'uncategorised';(cats[c]=cats[c]||[]).push(r)});
  var cr=Object.keys(cats).sort(function(a,b){return cats[b].length-cats[a].length||a.localeCompare(b)}).map(function(c){
    var L=cats[c];
    var pts=ms.map(function(m,i){var v=[];L.forEach(function(r){var cl=r.cells[i];if(cl&&cl.cmp)v.push(cl.ev.v)});return v.length?{i:i,v:median(v),n:v.length}:null}).filter(Boolean);
    return {label:esc(c.replace(/_/g,' ')),note:'n='+L.length,pts:pts.map(function(p){return {i:p.i,v:p.v,title:nm(ms[p.i])+' · '+c.replace(/_/g,' ')+': median '+p.v.toFixed(1)+' over '+p.n+' of '+L.length+' benchmarks'}}),cnt:pts.length};
  }).filter(function(x){return x.cnt>=2});
  if(ms.length>2){
  h+='<h3 class="h3">By category <small>median score per model over the comparable benchmarks in the category (n = benchmarks with 2+ comparable models; each model’s own count is in its tooltip); 0–100 scores only</small></h3>'+legendHtml(ms);
  h+=cr.length?stripsHtml(ms,cr,'n'):'<div class="empty">No category has comparable results for 2+ of these models.</div>';
  }
  /* full table */
  var shown2=shown,th='<th>Benchmark</th>'+ms.map(function(m){return '<th class="mh" style="--mcol:var(--'+m.cn+')">'+mlink(m)+'</th>'}).join('');
  var body=[],last='\u0000';
  shown2.forEach(function(r){
    var c=r.cat||'uncategorised';
    if(c!==last){body.push('<tr class="gh"><td colspan="'+(ms.length+1)+'">'+esc(c.replace(/_/g,' '))+'</td></tr>');last=c}
    body.push('<tr><td class="sticky"><a href="'+Z.link('bench',r.bench)+'">'+esc(r.bench)+'</a>'+(r.subset?'<small>'+esc(r.subset)+'</small>':'')+'</td>'+r.cells.map(function(cl,i){
      if(!cl)return '<td class="gr">'+NA+'</td>';
      var e=cl.ev,cls=cl.cmp?(r.win.indexOf(i)>=0?'best':''):'gr';
      var sub='<small>'+esc(kindTag(e))+(e.tier?' · tier '+esc(e.tier):'')+(e.eff?' · '+esc(e.eff):'')+'</small>';
      if(cl.cmp&&cl.n>1&&cl.hi-cl.lo>1)sub+='<small>'+cl.n+' sources: '+cl.lo.toFixed(1)+'–'+cl.hi.toFixed(1)+'</small>';
      if(!cl.cmp)sub+='<small>not comparable: '+esc(cl.why||'different protocol')+'</small>';
      if(cl.cmp&&r.ncmp<2)sub+='<small>no comparable counterpart</small>';
      return '<td class="'+cls+'"'+(cl.cmp?'':' title="'+esc('Not comparable with the other models: '+(cl.why||''))+'"')+'>'+Z.prov(e)+sub+'</td>'}).join('')+'</tr>');
  });
  h+='<details class="full"><summary>Full table with every source ('+shown2.length+' rows)</summary><div class="tw"><table class="mt"><thead><tr>'+th+'</tr></thead><tbody>'+body.join('')+'</tbody></table></div>';
  h+='<p class="rs" style="margin-top:6px">A cell is paired with others only when effort, harness, shots and metric all match (Z.comparable). Grey = shown for reference, not comparable. Higher is assumed better. Where one model has several sources under the same protocol, the best-tier one is shown and the range is noted. Scores come from the registry; none were re-run.'+(cut?' Showing the first '+CAP+' rows.':'')+'</p></details>';
  return h;
}

function priceQuality(ms,rows){
  var C=ms.map(cheapest),idx=[];
  ms.forEach(function(m,i){if(C[i]&&C[i].o!=null&&C[i].o>0)idx.push(i)});
  var none=ms.map(function(m,i){return idx.indexOf(i)<0?nm(m):null}).filter(Boolean),dropped=[],shared=[];
  function sharedOf(){return rows.filter(function(r){return inPct(r)&&idx.every(function(i){return r.cells[i]&&r.cells[i].cmp})})}
  /* if the priced models share nothing, drop the one with the fewest comparable results until they do */
  while(idx.length>=2&&!(shared=sharedOf()).length){
    var cnt=idx.map(function(i){return rows.filter(function(r){return r.cells[i]&&r.cells[i].cmp&&inPct(r)}).length}),k=cnt.indexOf(Math.min.apply(null,cnt));
    dropped.push(nm(ms[idx[k]]));idx.splice(k,1);
  }
  var h='';
  if(idx.length<2||!shared.length){
    h='<div class="empty">'+(idx.length<2?'Fewer than 2 of these models have a listed output price.':'The priced models share no benchmark under a comparable protocol.')+'</div>';
  }else{
    var pts=idx.map(function(i){var sc=shared.reduce(function(a,r){return a+r.cells[i].ev.v},0)/shared.length;
      return {x:C[i].o,y:sc,label:nm(ms[i]),r:7,color:ms[i].cn,title:nm(ms[i])+': '+usd(C[i].o)+' per 1M output tokens ('+C[i].prov+'), mean score '+sc.toFixed(1)+' over '+shared.length+' shared benchmarks'}});
    if(idx.length===2){var P2=idx.map(function(i,k){return pts[k]}),hiP=P2[0].x>=P2[1].x?0:1,loP=1-hiP;
      h='<div class="pq2">'+P2.map(function(p,k){return '<span><span class="dd" style="--mcol:var(--'+p.color+')"></span>'+mlink(ms[idx[k]])+' <span class="mono">'+usd(p.x)+' / 1M out · mean score '+p.y.toFixed(1)+'</span></span>'}).join('')+'</div><p class="rs">'+(P2[hiP].x/P2[loP].x>=1.05?esc(nm(ms[idx[hiP]]))+' costs '+fx(P2[hiP].x/P2[loP].x)+' more per output token and scores '+(P2[hiP].y>=P2[loP].y?(P2[hiP].y-P2[loP].y).toFixed(1)+' points higher':(P2[loP].y-P2[hiP].y).toFixed(1)+' points lower')+' on the '+shared.length+' shared benchmark'+(shared.length===1?'':'s')+' ('+esc(shared.slice(0,6).map(function(r){return r.bench}).join(', '))+(shared.length>6?', …':'')+'). ':'Both cost about the same per output token. ')+'Cheapest listed output price each; a mean over shared 0–100 benchmarks, not the head-to-head verdict.</p>';
    }else{
    h='<div id="cmp-pqc"></div><p class="rs">y = mean score over the <b>'+shared.length+'</b> benchmark'+(shared.length===1?'':'s')+' that all '+idx.length+' plotted models share under one protocol ('+esc(shared.slice(0,6).map(function(r){return r.bench}).join(', '))+(shared.length>6?', …':'')+'). x = cheapest listed output price, log scale. Up and to the left is better.</p>';
    setTimeout(function(){var el=document.getElementById('cmp-pqc');if(el)Z.chart.scatter(el,{points:pts,labelAll:true,legend:idx.map(function(i){return {label:nm(ms[i]),color:ms[i].cn}}),xLog:true,xLabel:'cheapest output $ / 1M tokens (log)',yLabel:'mean score, '+shared.length+' shared benchmarks'})},0);
    }
  }
  if(none.length)h+='<p class="rs">Not plotted, no listed output price: '+esc(none.join(', '))+'.</p>';
  if(dropped.length)h+='<p class="rs">Not plotted, priced but with no benchmark in common (comparable protocol) with the others: '+esc(dropped.join(', '))+'.</p>';
  return h;
}

function dataHtml(ms,DS){
  var order=['pretrain','midtrain','sft','preference','rl','referenced','eval'];
  var h='<div class="archgrid">'+ms.map(function(m){
    var tr=trainDs(m),ev=m.ds.length-tr.length,inner;
    if(!tr.length){
      var dblk=m.blockers&&/data/.test(m.blockers);inner='<div class="note" style="margin:6px 0">'+(dblk?'Publishes no training datasets':'No training datasets recorded in the registry (not verified as unpublished)')+'.'+(m.blockers&&/data/.test(m.blockers)?' Blocked on: '+esc(m.blockers.split(',').filter(function(b){return /data/.test(b)}).join(', ').replace(/_/g,' '))+'.':'')+'</div>';
    }else{
      var G={};tr.forEach(function(d){(G[d.role]=G[d.role]||[]).push(d)});
      var tot=0,known=0;tr.forEach(function(d){if(d.tokens){tot+=d.tokens;known++}});
      inner='<div class="rs">'+tr.length+' datasets; '+(known?num(tot)+' tokens listed across '+known:'no token counts published')+'</div>'+Object.keys(G).sort(function(a,b){return order.indexOf(a)-order.indexOf(b)}).map(function(r){
        return '<div class="rs" style="margin-top:8px;text-transform:uppercase;letter-spacing:.05em">'+esc(r)+' · '+G[r].length+'</div><ul class="dsl">'+G[r].map(function(d){var x=DS[d.dataset_id]||{};return '<li><a href="'+Z.link('dataset',d.dataset_id)+'">'+esc(x.name||'dataset '+d.dataset_id)+'</a><span class="mono" style="color:var(--mute)">'+(d.tokens?num(d.tokens)+' tok':'tokens n/a')+'</span></li>'}).join('')+'</ul>'}).join('');
    }
    return '<div class="acard" style="--mcol:var(--'+m.cn+')"><b>'+mlink(m)+'</b>'+inner+(ev?'<div class="rs" style="margin-top:8px">+ '+ev+' evaluation/reference sets</div>':'')+'</div>'}).join('')+'</div>';
  return h;
}

function costHtml(ms){
  var th='<th></th>'+ms.map(function(m){return '<th class="mh" style="--mcol:var(--'+m.cn+')">'+mlink(m)+'</th>'}).join('');
  var C=ms.map(cheapest),rows=[];
  var outs=C.map(function(c){return c&&c.o!=null?c.o:null}),mn=Math.min.apply(null,outs.filter(function(x){return x!=null}).concat([Infinity]));
  var ins=C.map(function(c){return c&&c.i!=null?c.i:null}),mni=Math.min.apply(null,ins.filter(function(x){return x!=null}).concat([Infinity]));
  function cell(f){return ms.map(function(m,i){return C[i]?f(C[i],i):'<td class="gr">'+NA+(m.access==='api_only'?'<small>no price listed</small>':'<small>no API listing</small>')+'</td>'}).join('')}
  var so=mkScale(outs),si=mkScale(ins);
  rows.push('<tr><td class="k">Cheapest output / 1M tokens'+logTag(so)+'</td>'+cell(function(c,i){return c.o==null?'<td class="gr">'+NA+'</td>':'<td'+(c.o===mn&&outs.filter(function(x){return x===mn}).length===1&&mn<Infinity?' class="best" title="cheapest of the compared models"':'')+'>'+usd(c.o)+'<small>'+(isFinite(mn)&&mn>0&&c.o>mn?fx(c.o/mn)+' the cheapest':'')+'</small>'+barHtml(so,c.o,ms[i].cn)+'</td>'})+'</tr>');
  rows.push('<tr><td class="k">Input / 1M tokens at that provider'+logTag(si)+'</td>'+cell(function(c,i){return c.i==null?'<td class="gr">'+NA+'</td>':'<td'+(c.i===mni&&ins.filter(function(x){return x===mni}).length===1?' class="best" title="cheapest of the compared models"':'')+'>'+usd(c.i)+barHtml(si,c.i,ms[i].cn)+'</td>'})+'</tr>');
  rows.push('<tr><td class="k">Provider</td>'+cell(function(c){return '<td>'+(c.url?Z.ext(c.url,c.prov):esc(c.prov))+(c.fp?' <span class="pill p-open">first party</span>':'')+'<small>'+(c.asof?'as of '+esc(Z.fmt.date(c.asof)):'')+'</small></td>'})+'</tr>');
  var med=ms.map(function(m){return median(listed(m).map(function(a){return price(a,'output')}))}),sm=mkScale(med);
  rows.push('<tr><td class="k">Median listed output / 1M tokens'+logTag(sm)+'</td>'+ms.map(function(m,i){return med[i]==null||!isFinite(med[i])?'<td class="gr" title="no API listing">'+NA+'</td>':'<td>'+usd(med[i])+'<small>across '+listed(m).length+' provider'+(listed(m).length===1?'':'s')+'</small>'+barHtml(sm,med[i],m.cn)+'</td>'}).join('')+'</tr>');
  var nb=ms.map(function(m){return m.api.length-listed(m).length});
  var spv=mkScale(ms.map(function(m){return listed(m).length||null}));
  rows.push('<tr><td class="k">Providers listed'+logTag(spv)+'</td>'+ms.map(function(m,i){return '<td>'+(listed(m).length||'<span style="color:var(--na)">0</span>')+(nb[i]?'<small>+ '+nb[i]+' batch tier'+(nb[i]>1?'s':'')+' not counted</small>':'')+barHtml(spv,listed(m).length,m.cn)+'</td>'}).join('')+'</tr>');
  var h='<div class="tw"><table class="mt"><thead><tr>'+th+'</tr></thead><tbody>'+rows.join('')+'</tbody></table></div>';
  h+='<h3 class="h3">Serving on your own GPUs <small>computed on demand by <span class="mono">zoo report fit</span>: a roofline upper bound, not a measurement</small></h3>';
  return h+serveControls()+'<div id="cmp-serve"></div>';
}

/* ---------- self-hosted serving: one Rust calculation (/api/fit), pickers on top ---------- */
var SERVE={gpu:'B200',gpus:'',ctx:131072,batch:1},SCTX=[8192,32768,131072,262144,1048576],SBATCH=[1,8,32,128];
function serveControls(){
  var L='display:flex;flex-direction:column;gap:4px;font-size:11px;letter-spacing:.05em;text-transform:uppercase;color:var(--mute)';
  var sel=function(id,lab,opts){return '<label style="'+L+'">'+lab+'<select id="'+id+'" aria-label="'+lab+'">'+opts+'</select></label>'};
  var o=function(v,t,cur){return '<option value="'+v+'"'+(String(v)===String(cur)?' selected':'')+'>'+t+'</option>'};
  return '<div class="panel" style="padding:10px;display:grid;grid-template-columns:minmax(170px,2fr) repeat(3,minmax(90px,1fr));gap:8px;align-items:end;margin:8px 0">'+
    sel('sv-gpu','GPU type','<option>'+esc(SERVE.gpu)+'</option>')+
    sel('sv-n','GPU count',o('','auto (min that fits)',SERVE.gpus)+[1,2,4,8,16,32].map(function(n){return o(n,n+'×',SERVE.gpus)}).join(''))+
    sel('sv-ctx','Context',SCTX.map(function(c){return o(c,ctxFmt(c),SERVE.ctx)}).join(''))+
    sel('sv-b','Batch (concurrent requests)',SBATCH.map(function(c){return o(c,c,SERVE.batch)}).join(''))+'</div>';
}
function serveRows(ms,F){
  var by={};F.models.forEach(function(r){by[r.slug]=r});
  var R=ms.map(function(m){return by[m.slug]||{error:'no answer'}});
  var cell=function(f,sc,key){return R.map(function(r,i){if(r.error)return '<td class="gr">'+NA+'<small>'+esc(r.error)+'</small></td>';var c=f(r,i);return c?c:'<td class="gr">'+NA+'</td>'}).join('')};
  var vals=function(k){return R.map(function(r){return r.error?null:r[k]})};
  var num_=function(label,k,fmt,opt){
    opt=opt||{};var v=vals(k),sc=mkScale(v),ok=v.filter(function(x){return x!=null}),best=ok.length>1?(opt.max?Math.max.apply(null,ok):Math.min.apply(null,ok)):null;
    return '<tr><td class="k"'+(opt.tip?' title="'+esc(opt.tip)+'"':'')+'>'+label+logTag(sc)+'</td>'+cell(function(r,i){var x=r[k];if(x==null)return null;return '<td'+(x===best?' class="best" title="'+(opt.max?'highest':'lowest')+' of the compared models"':'')+'>'+fmt(x,r)+(opt.sub?'<small>'+opt.sub(r)+'</small>':'')+barHtml(sc,x,ms[i].cn)+'</td>'})+'</tr>'};
  var g1=function(x){return x>=100?Math.round(x).toLocaleString('en-US'):x>=10?x.toFixed(1):x.toFixed(2)};
  var gn=F.gpu.name,P=F.price;
  var out=[];
  out.push('<tr><td class="k" title="smallest GPU count where weights + batch x KV cache fit in 90% of device memory">Min GPUs to fit</td>'+cell(function(r,i){return r.min_gpus==null?'<td class="gr">'+NA+'<small>does not fit on '+F.max_gpus_searched+' GPUs</small></td>':'<td>'+r.min_gpus+'× '+esc(gn)+'<small>'+(r.gpus!==r.min_gpus&&r.gpus!=null?'using '+r.gpus+'×'+(r.fits?'':', does not fit'):'using '+r.gpus+'×')+'</small></td>'})+'</tr>');
  out.push(num_('Memory: weights + KV','total_gb',function(x,r){return g1(r.weights_gb)+' + '+g1(r.kv_gb)+' GB'},{sub:function(r){return 'total '+g1(r.total_gb)+' GB'+(r.fits?'':' · <b>does not fit</b>')}}));
  out.push(num_('Decode tok/s per GPU','decode_tok_s_per_gpu',function(x){return g1(x)},{max:1,tip:'whole batch, divided by GPU count'}));
  out.push(num_('Decode tok/s total','decode_tok_s_total',function(x){return g1(x)},{max:1,sub:function(r){return g1(r.tok_s_per_user)+' tok/s per request'}}));
  out.push('<tr><td class="k" title="which limit sets the step time: reading bytes from memory, or tensor-core FLOPs">Bound</td>'+cell(function(r){return r.bound?'<td>'+esc(r.bound)+'<small>'+esc(r.tensor_precision)+' peak</small></td>':null})+'</tr>');
  out.push(num_('GFLOP per token','gflop_per_token',function(x){return g1(x)},{tip:'2 x active params + attention over the context'}));
  out.push(num_('TFLOP per 1M tokens','tflop_per_1m_tokens',function(x){return Math.round(x).toLocaleString('en-US')}));
  out.push(num_('Self-hosted $ / 1M output tokens','self_hosted_usd_per_1m_tokens',function(x){return usd(x)},{sub:function(r){return P?r.gpus+'× '+esc(gn)+' at $'+P.usd_per_hour+'/h':''},tip:'GPUs x cheapest rental $/h / (total tok/s x 3600) x 1e6, full utilisation'}));
  return '<div class="tw"><table class="mt"><thead><tr><th>'+esc(gn)+' · '+ctxFmt(F.ctx)+' · batch '+F.batch+'</th>'+ms.map(function(m){return '<th class="mh" style="--mcol:var(--'+m.cn+')">'+esc(nm(m))+'</th>'}).join('')+'</tr></thead><tbody>'+out.join('')+'</tbody></table></div>'+
    '<p class="rs">Cheapest rental: '+(P?esc(P.provider)+', $'+P.usd_per_hour+'/GPU-hour, as of '+esc(P.as_of||'?'):'no rental price recorded for this GPU')+'. '+esc(F.assumptions.slice(0,5).join(' '))+'</p>';
}
function wireServe(el,ms){
  var box=el.querySelector('#cmp-serve');if(!box)return;
  var $=function(id){return el.querySelector('#'+id)};
  function load(){
    box.innerHTML='<div class="empty">Computing…</div>';
    Z.data.fit(ms.map(function(m){return m.slug}),SERVE).then(function(F){box.innerHTML=serveRows(ms,F)}).catch(function(e){box.innerHTML='<div class="empty">Serving calculation unavailable: '+esc(e.message)+'</div>'});
  }
  Z.data.hardware().then(function(HW){
    var g=$('sv-gpu');g.innerHTML=HW.slice().sort(function(a,b){return a.memory_gb-b.memory_gb||a.name.localeCompare(b.name)}).map(function(h){return '<option value="'+esc(h.name)+'"'+(h.name===SERVE.gpu?' selected':'')+'>'+esc(h.name)+' · '+h.memory_gb+' GB</option>'}).join('');
  });
  [['sv-gpu','gpu'],['sv-n','gpus'],['sv-ctx','ctx'],['sv-b','batch']].forEach(function(p){$(p[0]).onchange=function(){SERVE[p[1]]=this.value;load()}});
  load();
}

function openHtml(ms,CAT){
  var th='<th>Component</th>'+ms.map(function(m){return '<th class="mh" style="--mcol:var(--'+m.cn+')">'+mlink(m)+'</th>'}).join('');
  var body=[],nreq=CAT.components.filter(function(c){return c.req}).length;
  CAT.components.forEach(function(c,i){
    if(i===nreq)body.push('<tr class="gh"><td colspan="'+(ms.length+1)+'">Bonus (do not affect the verdict)</td></tr>');
    body.push('<tr><td class="k" title="'+esc(c.description)+'">'+esc(c.name.replace(/_/g,' '))+'</td>'+ms.map(function(m){
      var it=m.items&&m.items[c.name];
      return '<td class="open-c" title="'+esc(it&&it.e?it.e:'')+'">'+Z.pill(it?it.s:'unknown')+(it&&it.l?'<small>'+esc(it.l)+'</small>':'')+'</td>'}).join('')+'</tr>');
  });
  body.push('<tr class="sum"><td>Required components open</td>'+ms.map(function(m){var v=Z.verdict(m);return '<td class="open-c">'+(m.n_req!=null?m.n_open+' / '+m.n_req:NA)+'<small>'+esc(v.t)+'</small></td>'}).join('')+'</tr>');
  return '<div class="tw"><table class="mt"><thead><tr>'+th+'</tr></thead><tbody>'+body.join('')+'</tbody></table></div><p class="rs" style="margin-top:6px">Hover a cell for the evidence. "unchecked" means nobody has verified the component yet, not that it is closed.</p>';
}

/* ---------- empty state ---------- */
function suggestions(C){
  var M=C.models.filter(function(m){return m.rel&&m.ptot&&m.evals.length>=10}),out=[];
  var byRel=function(a,b){return b.rel.localeCompare(a.rel)};
  var fo=M.filter(function(m){return m.cls==='fully_open'}).sort(byRel);
  for(var i=0;i<fo.length&&out.length<1;i++)for(var j=i+1;j<fo.length;j++){var r=fo[i].ptot/fo[j].ptot;if(r>.5&&r<2){out.push({t:'Two recent fully-open models of similar size',s:[fo[i].slug,fo[j].slug],d:nm(fo[i])+' ('+num(fo[i].ptot)+') vs '+nm(fo[j])+' ('+num(fo[j].ptot)+')'});break}}
  var ow=M.filter(function(m){return m.cls!=='fully_open'&&m.cls!=='proprietary'&&m.active}).sort(byRel);
  for(var a=0;a<ow.length&&out.length<2;a++)for(var b=a+1;b<ow.length;b++){var q=ow[a].ptot/ow[b].ptot;if(q>.4&&q<2.5&&ow[a].org!==ow[b].org){out.push({t:'Two recent open-weights flagships from different labs',s:[ow[a].slug,ow[b].slug],d:nm(ow[a])+' vs '+nm(ow[b])});break}}
  var small=fo[0],big=ow.filter(function(m){return m.ptot>1e11})[0];
  if(small&&big)out.push({t:'A fully-open model against a large open-weights one',s:[small.slug,big.slug,(ow[0]&&ow[0].slug!==big.slug?ow[0].slug:ow[1].slug)].filter(Boolean),d:'what does "fully open" cost in benchmark score?'});
  return out.slice(0,3);
}
function emptyState(el,C,have,bad){
  var sg=suggestions(C),tray=Z.pick.list();
  el.innerHTML='<section class="panel detail cmp">'+(have.length?'<div class="mchips" id="cmp-head"></div>':'')+
    '<h2 class="sec">Compare models side by side</h2><p class="sec-sub">Pick 2 to '+MAXM+' models. '+(bad.length?'Unknown slug'+(bad.length>1?'s':'')+' ignored: '+esc(bad.join(', '))+'. ':'')+'In the model list, use the <span class="pickbtn" style="display:inline-block">+ compare</span> button on a row to add it to the tray at the bottom of the screen, then press Compare. Or search a model name below.</p>'+
    '<div class="mchips"><div class="addbox"><input type="search" id="cmp-add" placeholder="Add a model (type a name)…" autocomplete="off" aria-label="Add a model"><div class="sugg" id="cmp-sugg" hidden></div></div></div>'+
    (tray.length>=2?'<p><a href="'+Z.link('compare',tray.join(','))+'"><b>Compare the '+tray.length+' models in your tray</b></a></p>':'')+
    '<h3 class="h3">Suggested comparisons <small>picked from the registry</small></h3><div class="sugg-list">'+sg.map(function(s){return '<div><a href="'+Z.link('compare',s.s.join(','))+'">'+esc(s.t)+'</a><div class="rs">'+esc(s.d)+'</div></div>'}).join('')+'</div></section>';
  if(have.length){var hd=el.querySelector('#cmp-head');hd.outerHTML='<div class="mchips">'+have.map(function(m){return '<div class="mc" style="--mcol:var(--c1)"><div><b>'+mlink(m)+'</b><small>'+esc(m.org||'')+'</small></div><button type="button" data-rm="'+esc(m.slug)+'" aria-label="Remove">×</button></div>'}).join('')+'</div>'}
  wire(el,C,have);
}

/* ---------- wiring: chips, add box ---------- */
function setList(slugs){Z.go('compare',slugs.join(','),Z.params().params)}
function wire(el,C,ms){
  var cur=ms.map(function(m){return m.slug});
  el.querySelectorAll('[data-rm]').forEach(function(b){b.onclick=function(){var s=b.dataset.rm;Z.pick.remove(s);setList(cur.filter(function(x){return x!==s}))}});
  var inp=el.querySelector('#cmp-add'),box=el.querySelector('#cmp-sugg');
  if(!inp)return;
  var sel=-1,list=[];
  function pickIt(m){if(cur.length>=MAXM)return;Z.pick.add(m.slug);setList(cur.concat([m.slug]))}
  function draw(){
    var q=inp.value.trim().toLowerCase();
    if(!q){box.hidden=true;return}
    var toks=q.split(/\s+/);
    list=C.models.filter(function(m){return cur.indexOf(m.slug)<0&&toks.every(function(t){return (m.slug+' '+(m.name||'')+' '+(m.org||'')).toLowerCase().indexOf(t)>=0})}).sort(function(a,b){var as=(a.name||a.slug).toLowerCase().indexOf(q)===0?0:1,bs=(b.name||b.slug).toLowerCase().indexOf(q)===0?0:1;return as-bs||(b.rel||'').localeCompare(a.rel||'')}).slice(0,8);
    sel=list.length?0:-1;
    box.innerHTML=list.length?list.map(function(m,i){return '<button type="button" data-i="'+i+'"'+(i===sel?' class="on"':'')+'><span>'+esc(nm(m))+'</span><span style="color:var(--mute)">'+esc(m.org||'')+(m.ptot?' · '+num(m.ptot):'')+'</span></button>'}).join(''):'<div style="padding:8px 10px;color:var(--mute)">No model matches.</div>';
    box.hidden=false;
    box.querySelectorAll('button').forEach(function(b){b.onmousedown=function(e){e.preventDefault();pickIt(list[+b.dataset.i])}});
  }
  inp.oninput=draw;inp.onfocus=draw;
  inp.onblur=function(){setTimeout(function(){box.hidden=true},120)};
  inp.onkeydown=function(e){
    if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();if(!list.length)return;sel=(sel+(e.key==='ArrowDown'?1:-1)+list.length)%list.length;box.querySelectorAll('button').forEach(function(b,i){b.className=i===sel?'on':''})}
    else if(e.key==='Enter'&&sel>=0&&list[sel]){e.preventDefault();pickIt(list[sel])}
    else if(e.key==='Escape'){box.hidden=true}
  };
}

/* ---------- sticky table of contents ---------- */
function wireToc(el){
  var links=[].slice.call(el.querySelectorAll('.cmp-toc a'));
  links.forEach(function(a){a.onclick=function(e){e.preventDefault();var t=el.querySelector('#'+a.dataset.to);if(t)t.scrollIntoView({behavior:'smooth',block:'start'})}});
  var secs=links.map(function(a){return el.querySelector('#'+a.dataset.to)});
  function upd(){
    var cur=0;secs.forEach(function(s,i){if(s&&s.getBoundingClientRect().top<90)cur=i});
    links.forEach(function(a,i){if(i===cur){a.setAttribute('aria-current','true');var bx=a.parentNode;if(bx.scrollWidth>bx.clientWidth)bx.scrollLeft=a.offsetLeft-20}else a.removeAttribute('aria-current')});
  }
  window.addEventListener('scroll',upd,{passive:true});upd();
  var obs=new MutationObserver(function(){if(!document.body.contains(el)){window.removeEventListener('scroll',upd);obs.disconnect()}});
  obs.observe(document.body,{childList:true,subtree:true});
}

/* ---------- view ---------- */
function render(el,arg,params){
  injectCss();
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return Promise.all([Z.data.catalog(),Z.data.datasets()]).then(function(r){
    var C=r[0],DS=r[1],by={};DSMAP=DS;FA.setDatasets(DS);
    C.models.forEach(function(m){by[m.slug]=m});
    var want=String(arg||'').split(',').map(function(s){return s.trim()}).filter(Boolean),seen={},ms=[],bad=[];
    want.forEach(function(s){if(seen[s])return;seen[s]=1;if(by[s]){if(ms.length<MAXM)ms.push(by[s])}else bad.push(s)});
    if(ms.length<2){emptyState(el,C,ms,bad);return}
    /* a model's colour follows its position in the URL; slots are c1..c6 */
    ms=ms.map(function(m,i){return Object.assign({},m,{cn:'c'+(i+1),col:'var(--c'+(i+1)+')'})});
    var onlyDiff=params.diff!=='0',all=params.all==='1';
    var rows=buildBench(ms),sentences=diffs(ms,rows);
    var sec=function(id,title,sub,body){return '<section class="panel detail" id="'+id+'"><h2 class="sec">'+title+'</h2>'+(sub?'<p class="sec-sub">'+sub+'</p>':'')+'<div class="body">'+body+'</div></section>'};
    var TOC=[['cmp-sum','Summary'],['cmp-h2h','Head-to-head'],['cmp-bench','Benchmarks'],['cmp-pq','Price vs quality'],['cmp-spec','Specs'],['cmp-arch','Architecture'],['cmp-data','Training data'],['cmp-cost','Cost &amp; serving'],['cmp-open','Openness']];
    el.innerHTML='<div class="cmp"><nav class="cmp-toc" aria-label="Sections">'+TOC.map(function(t){return '<a href="#" data-to="'+t[0]+'">'+t[1]+'</a>'}).join('')+'</nav>'+
      '<section class="panel detail" id="cmp-sum">'+(bad.length?'<div class="note">Unknown model'+(bad.length>1?'s':'')+' ignored: '+esc(bad.join(', '))+'</div>':'')+head(ms)+
        '<h2 class="sec">What actually differs</h2><p class="sec-sub">Generated from the registry data for these '+ms.length+' models. Nothing is stated that the data does not support.</p><ol class="diffs">'+sentences.map(function(s){return '<li>'+s+'</li>'}).join('')+'</ol></section>'+
      sec('cmp-h2h','Head-to-head','Who is ahead on benchmarks, from the one comparison policy (docs/rules/compare.md): each family weighs 1, each category weighs 1, scores are z-normalised against all models.','<div id="h2-body"></div>')+
      sec('cmp-bench','Benchmarks','Raw results by benchmark, grouped by category. The verdict (who is ahead, by how much) is only in Head-to-head, which applies the one comparison policy. Higher is assumed better.',benchSection(ms,rows,all))+
      sec('cmp-pq','Price vs quality','Does paying more buy a better score? Only benchmarks every plotted model has under the same protocol are averaged.',priceQuality(ms,rows))+
      sec('cmp-spec','Specs','',specHtml(ms,onlyDiff))+
      sec('cmp-arch','Architecture side by side','Layer groups by block type, scaled by layer count.',archHtml(ms))+
      sec('cmp-data','Training data','Datasets each model links to (evaluation sets excluded). A model that lists none has published nothing about its training data.',dataHtml(ms,DS))+
      sec('cmp-cost','Cost &amp; serving','Cheapest and median listed API price per model (batch tiers excluded), and what serving it yourself would need and cost, computed from the architecture for the GPU you pick.',costHtml(ms))+
      sec('cmp-open','Openness','Component by component, from the openness audit.',openHtml(ms,C))+'</div>';
    wire(el,C,ms);wireServe(el,ms);wireToc(el);
    ZH2H.mount(el.querySelector('#h2-body'),ms,el.querySelector('#h2-sent'));
    var cd=el.querySelector('#cmp-diff');
    if(cd)cd.onchange=function(){Z.setParams({diff:cd.checked?null:'0'});el.querySelector('#cmp-spec .body').innerHTML=specHtml(ms,cd.checked);rebind()};
    function rebind(){var c2=el.querySelector('#cmp-diff');if(c2)c2.onchange=function(){Z.setParams({diff:c2.checked?null:'0'});el.querySelector('#cmp-spec .body').innerHTML=specHtml(ms,c2.checked);rebind()}}
    function bindB(){el.querySelectorAll('input[name="cmp-bf"]').forEach(function(rb){rb.onchange=function(){
      var a=rb.value==='all';Z.setParams({all:a?'1':null});el.querySelector('#cmp-bench .body').innerHTML=benchSection(ms,rows,a);bindB()}})}
    bindB();
  });
}

Z.view('compare',{title:'Compare models',nav:false,group:'models',render:render});
})();
