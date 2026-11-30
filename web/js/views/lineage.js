/* lineage.js: lineage DAGs (#/lineage?kind=dataset|model), data-mix pages (#/mixes, #/mix/<dataset id>) and pipeline-step pages (#/steps, #/step/<type>).
   Data: GET /api/lineage, /api/mix, /api/mixes, /api/steps, /api/step (py/lineage_api.py). Also adds a lineage graph and a composition chart to #/dataset/<id> and a lineage graph to #/model/<slug>.
   Every node, segment and value links to its page or filters the table below it; a missing value says "unknown". */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var UNK='<span style="color:var(--na);font-style:italic">unknown</span>';
function get(u){return fetch(u).then(function(r){return r.json().then(function(j){if(!r.ok)throw new Error(j.error||'HTTP '+r.status);return j})})}
function tok(x){return x==null?UNK:Z.fmt.params(x)}
function pct(x){return x==null?UNK:(x>=10?x.toFixed(1):x>=1?x.toFixed(1):x.toFixed(2))+'%'}
var DCOL={web:'var(--c1)',code:'var(--c2)',math:'var(--c3)',science:'var(--c5)',reference:'var(--c6)',reasoning:'var(--c8)',synthetic:'var(--c7)',other:'var(--na)'};
var CYC=['--c1','--c2','--c3','--c4','--c5','--c6','--c7','--c8'];
var RELC={derived_from:'--c1',subset_of:'--c6',filtered_from:'--c3',synthetic_from:'--c8',component:'--na',finetune:'--c2',continued_pretrain:'--c5',successor:'--c7',distill:'--c4',merge:'--c8',quant:'--c6'};
var RELT={derived_from:'derived from',subset_of:'subset of',filtered_from:'filtered from',synthetic_from:'synthetic from',component:'component of mix',finetune:'fine-tuned from',continued_pretrain:'continued pretraining of',successor:'successor of'};
function rc(r){return 'var('+(RELC[r]||'--mute')+')'}
(function(){var s=document.createElement('style');s.textContent='.ln-n rect{fill:var(--panel);stroke:var(--line);stroke-width:1}.ln-n:hover rect{stroke:var(--accent);stroke-width:2}.ln-n.f rect{stroke:var(--accent);stroke-width:2.5;fill:var(--soft)}.ln-n text{fill:var(--ink);font-size:11px;font-family:var(--font-body)}.ln-n text.s{fill:var(--mute);font-size:9.5px}.ln-e{fill:none;stroke-width:1.4;opacity:.75}.ln-e:hover{stroke-width:3;opacity:1}.ln-box{overflow:auto;border:1px solid var(--line);border-radius:8px;background:var(--panel)}.mx-seg{cursor:pointer;display:block;height:100%}.mx-seg.dim{opacity:.25}.ln-tbl{width:100%;font-size:12px;border-collapse:collapse}.ln-tbl th,.ln-tbl td{padding:4px 6px;border-top:1px solid var(--line);text-align:left;vertical-align:top}.ln-tbl th{color:var(--mute);font-weight:500}.ln-tbl td.r{text-align:right}';document.head.appendChild(s)})();

/* ---------- DAG ---------- */
function nodeHref(kind,n){return kind==='model'?Z.link('model',n.slug):Z.link('dataset',n.id)}
function nodeSub(kind,n){return kind==='model'?[n.date||'date unknown',n.params?Z.fmt.params(n.params):null].filter(Boolean).join(' · '):[n.tokens?Z.fmt.params(n.tokens)+' tok':null,n.lic,n.to].filter(Boolean).join(' · ')||'size unknown'}
function dag(G,opts){
  opts=opts||{};var N=G.nodes,E=G.edges,kind=G.kind;if(!N.length)return '<div class="empty">No lineage recorded.</div>';
  var NW=170,NH=34,GX=70,GY=10,by={},cols={};N.forEach(function(n){by[n.id]=n;(cols[n.lv]=cols[n.lv]||[]).push(n)});
  var L=Object.keys(cols).map(Number).sort(function(a,b){return a-b});
  /* order within a column: barycentre of neighbours in the previous column, 3 sweeps */
  L.forEach(function(l){cols[l].sort(function(a,b){return String(a.name).localeCompare(String(b.name))})});
  for(var it=0;it<3;it++)L.forEach(function(l){if(!l)return;var pos={};cols[l-1]&&cols[l-1].forEach(function(n,i){pos[n.id]=i});
    cols[l].forEach(function(n){var s=0,k=0;E.forEach(function(e){if(e.t===n.id&&pos[e.s]!=null){s+=pos[e.s];k++}});n.bc=k?s/k:1e3});cols[l].sort(function(a,b){return a.bc-b.bc})});
  var maxn=Math.max.apply(null,L.map(function(l){return cols[l].length})),H=maxn*(NH+GY)+GY,W=L.length*(NW+GX)-GX+20;
  L.forEach(function(l,ci){var c=cols[l],off=(H-c.length*(NH+GY)+GY)/2;c.forEach(function(n,i){n.x=10+ci*(NW+GX);n.y=off+i*(NH+GY)})});
  var s='<svg width="'+W+'" height="'+H+'" viewBox="0 0 '+W+' '+H+'" role="img" aria-label="lineage graph">';
  E.forEach(function(e){var a=by[e.s],b=by[e.t];if(!a||!b)return;var x1=a.x+NW,y1=a.y+NH/2,x2=b.x,y2=b.y+NH/2,dx=Math.max(30,(x2-x1)/2);
    var back=x2<=x1;if(back){x1=a.x+NW;x2=b.x}
    s+='<path class="ln-e" d="M'+x1+' '+y1+' C'+(x1+dx)+' '+y1+' '+(x2-dx)+' '+y2+' '+x2+' '+y2+'" stroke="'+rc(e.rel)+'"'+(e.rel==='component'?' stroke-dasharray="4 3"':'')+'><title>'+esc(a.name)+' → '+esc(b.name)+': '+esc((RELT[e.rel]||e.rel)+(e.share!=null?' ('+e.share+'% of the mix)':''))+'</title></path>'});
  N.forEach(function(n){var nm=String(n.name||'?'),sh=nm.length>26?nm.slice(0,25)+'…':nm;
    s+='<a href="'+esc(nodeHref(kind,n))+'" class="ln-n'+(n.id===G.focus?' f':'')+'"><g><title>'+esc(nm+' — '+nodeSub(kind,n))+'</title><rect x="'+n.x+'" y="'+n.y+'" width="'+NW+'" height="'+NH+'" rx="6"/><text x="'+(n.x+7)+'" y="'+(n.y+14)+'">'+esc(sh)+'</text><text class="s" x="'+(n.x+7)+'" y="'+(n.y+27)+'">'+esc(nodeSub(kind,n).slice(0,34))+'</text></g></a>'});
  return '<div class="ln-box" style="max-height:'+(opts.maxh||560)+'px">'+s+'</svg></div>'}
function legendOf(G){var seen={};G.edges.forEach(function(e){seen[e.rel]=1});
  return '<div style="display:flex;gap:12px;flex-wrap:wrap;font-size:11px;color:var(--mute);margin:4px 0">'+Object.keys(seen).map(function(r){return '<span><i style="display:inline-block;width:18px;height:0;border-top:2px '+(r==='component'?'dashed':'solid')+' '+rc(r)+';vertical-align:middle"></i> '+esc(RELT[r]||r)+'</span>'}).join('')+'<span>arrow: origin → derived; click a box for its page</span></div>'}

/* ---------- #/lineage ---------- */
function lineageView(el,arg,P){
  var kind=P.kind==='model'?'model':'dataset',comps=P.comps==='1',q=(P.q||'').toLowerCase(),all=P.all==='1';
  var url=function(o){return Z.link('lineage','',Object.assign({kind:kind,comps:comps?'1':null,q:q||null,all:all?'1':null},o))};
  el.innerHTML='<section class="panel detail"><div class="empty">Loading lineage…</div></section>';
  return get('api/lineage?all=1&kind='+kind+(comps?'&comps=1':'')).then(function(D){
    var gs=D.groups.filter(function(g){return !q||g.nodes.some(function(n){return String(n.name).toLowerCase().indexOf(q)>=0})}),shown=all?gs:gs.slice(0,8);
    var nn=D.groups.reduce(function(a,g){return a+g.nodes.length},0);
    var h='<div class="dh"><div><h2>Lineage <small style="font-weight:400;color:var(--mute)">what each '+kind+' was built from</small></h2><div class="sub"><span>'+D.groups.length+' connected families, '+nn+' '+kind+'s, '+D.edges+' links from <code>'+(kind==='model'?'model_relations':'dataset_relations')+(comps?' + dataset_components':'')+'</code></span></div></div></div>'+
      '<div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin:8px 0"><a class="chip" aria-pressed="'+(kind==='dataset')+'" href="'+esc(url({kind:'dataset'}))+'">Datasets</a><a class="chip" aria-pressed="'+(kind==='model')+'" href="'+esc(url({kind:'model'}))+'">Models</a>'+
      (kind==='dataset'?'<a class="chip" aria-pressed="'+comps+'" href="'+esc(url({comps:comps?null:'1'}))+'">'+(comps?'with':'without')+' mix components (click to toggle)</a>':'')+
      '<input type="search" id="lnq" value="'+esc(q)+'" placeholder="find a '+kind+'…" style="width:220px"></div>';
    h+=shown.map(function(g){var big=g.nodes.slice().sort(function(a,b){return (b.tokens||b.params||0)-(a.tokens||a.params||0)})[0];
      return '<section class="panel" style="margin:10px 0;padding:8px 10px"><div style="font-size:13px;margin-bottom:4px"><b>'+g.nodes.length+' '+kind+'s, '+g.edges.length+' links</b> <span style="color:var(--mute)">· includes <a href="'+esc(nodeHref(kind,big))+'">'+esc(big.name)+'</a></span></div>'+legendOf(g)+dag(g,{maxh:480})+'</section>'}).join('')||'<div class="empty">No family matches.</div>';
    if(gs.length>shown.length)h+='<p><a href="'+esc(url({all:'1'}))+'">show all '+gs.length+' families</a></p>';
    el.innerHTML=h;var i=el.querySelector('#lnq');i.onkeydown=function(e){if(e.key==='Enter')location.hash=url({q:i.value.trim(),all:null})};
  }).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(e.message)+'</div></section>'})}
Z.view('lineage',{title:'Lineage',nav:false,group:'datasets',render:lineageView});

/* embedded lineage block for a dataset / model page */
function lineageBlock(kind,id,box){
  return get('api/lineage?kind='+kind+'&id='+encodeURIComponent(id)+'&depth=2').then(function(G){
    if(G.nodes.length<2){box.innerHTML='<h3 class="h3">Lineage</h3><div class="empty">No parent, child or mix link is recorded for this '+kind+'. <a href="'+esc(Z.link('lineage','',{kind:kind}))+'">All lineage</a></div>';return}
    box.innerHTML='<h3 class="h3">Lineage <small>'+G.nodes.length+' '+kind+'s, '+G.edges.length+' links within 2 steps</small></h3>'+legendOf(G)+dag(G,{maxh:420})+'<p style="font-size:12px"><a href="'+esc(Z.link('lineage','',{kind:kind}))+'">All '+kind+' lineage</a></p>'})
  .catch(function(e){box.innerHTML=''})}

/* ---------- mix chart ---------- */
function groupKey(mode,c){return mode==='source'?c.name:mode==='domain'?c.dom:mode==='language'?(c.lang||'unknown'):(c.lic||'unknown')}
function colOf(mode,k,i){return mode==='domain'?DCOL[k]:k==='unknown'||k==='other'?'var(--na)':'var('+CYC[i%CYC.length]+')'}
function mixChart(M,box,mode0){
  var C=M.components;if(!C.length){box.innerHTML='<div class="empty">No components recorded for this dataset.</div>';return}
  var mode=mode0||'domain',sel=null;
  var sum=C.reduce(function(a,c){return a+(c.share_pct||0)},0),den=Math.max(sum,100);
  function draw(){
    var G={},ord=[];C.forEach(function(c){var k=groupKey(mode,c);if(!G[k]){G[k]={k:k,w:0,tok:0,items:[]};ord.push(k)}G[k].w+=c.share_pct||0;G[k].tok+=c.tokens||0;G[k].items.push(c)});
    ord.sort(function(a,b){return G[b].w-G[a].w});var gap=Math.max(0,100-sum),h='';
    h+='<div style="display:flex;gap:6px;margin:6px 0">'+['source','domain','language','licence'].map(function(m){return '<button type="button" class="chip" data-m="'+m+'" aria-pressed="'+(m===mode)+'">by '+m+'</button>'}).join('')+'</div>';
    h+='<div role="img" aria-label="composition by '+mode+'" style="display:flex;height:30px;border-radius:6px;overflow:hidden;gap:1px;background:var(--soft)">'+ord.map(function(k,i){var g=G[k];if(!(g.w>0))return '';
      return '<a class="mx-seg'+(sel&&sel!==k?' dim':'')+'" data-k="'+esc(k)+'" style="width:'+(100*g.w/den).toFixed(3)+'%;background:'+colOf(mode,k,i)+'" title="'+esc(k+': '+pct(g.w)+(g.tok?', '+Z.fmt.params(g.tok)+' tokens':'')+' (click to filter the table)')+'"></a>'}).join('')+(gap>0.5?'<span style="width:'+(100*gap/den).toFixed(2)+'%;background:repeating-linear-gradient(45deg,var(--na-bg),var(--na-bg) 4px,var(--line) 4px,var(--line) 6px)" title="'+pct(gap)+' of the mix has no recorded component"></span>':'')+'</div>';
    h+='<div style="display:flex;gap:4px 12px;flex-wrap:wrap;font-size:11px;color:var(--mute);margin:4px 0">'+ord.slice(0,14).map(function(k,i){var g=G[k];return '<a href="#" data-k="'+esc(k)+'" style="color:inherit;text-decoration:none"><i style="display:inline-block;width:9px;height:9px;border-radius:2px;background:'+colOf(mode,k,i)+'"></i> '+esc(k.length>30?k.slice(0,29)+'…':k)+' <b style="color:var(--ink)">'+(g.w?pct(g.w):'?')+'</b></a>'}).join('')+(ord.length>14?'<span>+'+(ord.length-14)+' more</span>':'')+'</div>';
    if(Math.abs(sum-100)>2)h+='<div style="font-size:11px;color:var(--c3)">recorded shares sum to '+sum.toFixed(1)+'%'+(gap>0.5?' (hatched = '+pct(gap)+' unrecorded)':'')+'</div>';
    var rows=C.filter(function(c){return !sel||groupKey(mode,c)===sel});
    h+='<div style="overflow-x:auto"><table class="ln-tbl"><thead><tr><th>Source</th><th class="r">Share</th><th class="r">Tokens</th><th>Domain</th><th>Language</th><th>Licence</th><th>Data dates</th><th>Origin</th></tr></thead><tbody>'+rows.map(function(c){
      var dt=c.data_from||c.data_to?esc((c.data_from||'?')+' → '+(c.data_to||'?')):UNK;
      return '<tr><td>'+(c.child_id?'<a href="'+esc(Z.link('dataset',c.child_id))+'">'+esc(c.name)+'</a>':esc(c.name))+'</td><td class="r">'+pct(c.share_pct)+(c.derived?'<small title="computed from tokens"> *</small>':'')+'</td><td class="r"'+(c.tokens_est?' title="estimated from share x mix size"':'')+'>'+(c.tokens_est?'~':'')+tok(c.tokens)+'</td>'+
        '<td><a href="#" data-sm="domain" data-sk="'+esc(c.dom)+'" style="color:inherit"><i style="display:inline-block;width:8px;height:8px;border-radius:2px;background:'+DCOL[c.dom]+'"></i> '+esc(c.dom)+'</a></td><td>'+(c.lang?'<a href="#" data-sm="language" data-sk="'+esc(c.lang)+'">'+esc(c.lang)+'</a>':UNK)+'</td><td>'+(c.lic?'<a href="#" data-sm="licence" data-sk="'+esc(c.lic)+'" title="'+(c.lic_mix?'licence of the whole mix (the component row has none)':'licence of the component')+'">'+esc(c.lic)+(c.lic_mix?' (mix)':'')+'</a>':UNK)+'</td><td>'+dt+'</td><td style="color:var(--mute)" title="'+esc(c.note)+'">'+esc(c.src||'')+(c.note?' · '+esc(c.note.slice(0,60)):'')+'</td></tr>'}).join('')+'</tbody></table></div>'+(sel?'<p style="font-size:12px"><a href="#" data-k="">clear filter ('+esc(sel)+')</a></p>':'');
    box.innerHTML=h;
    box.querySelectorAll('[data-m]').forEach(function(b){b.onclick=function(){mode=b.dataset.m;sel=null;draw()}});
    box.querySelectorAll('[data-k]').forEach(function(a){a.onclick=function(e){e.preventDefault();sel=a.dataset.k===sel?null:(a.dataset.k||null);draw()}});
    box.querySelectorAll('[data-sm]').forEach(function(a){a.onclick=function(e){e.preventDefault();mode=a.dataset.sm;sel=a.dataset.sk;draw()}})}
  draw()}
function mixBlock(id,box){
  return get('api/mix?id='+id).then(function(M){
    if(!M.components.length){box.innerHTML='';return}
    box.innerHTML='<h3 class="h3">Data mix <small>'+M.components.length+' components</small></h3><p style="font-size:12px;margin:0"><a href="'+esc(Z.link('mix',id))+'">full mix page</a></p><div class="mxc"></div>';mixChart(M,box.querySelector('.mxc'))}).catch(function(){box.innerHTML=''})}

function mixView(el,arg){
  if(!arg)return mixIndex(el);
  el.innerHTML='<section class="panel detail"><div class="empty">Loading mix…</div></section>';
  return get('api/mix?id='+encodeURIComponent(arg)).then(function(M){var d=M.dataset;
    el.innerHTML='<section class="panel detail"><p class="mut" style="margin:0"><a href="'+esc(Z.link('mixes'))+'">← All data mixes</a></p><div class="dh"><div><h2>'+esc(d.name)+' <small style="font-weight:400;color:var(--mute)">composition</small></h2><div class="sub"><span><a href="'+esc(Z.link('dataset',d.id))+'">dataset page</a></span><span>'+tok(d.size_tokens)+' tokens</span><span>'+(d.lic||d.license_raw?esc(d.lic||d.license_raw):'licence unknown')+'</span><span>data '+(d.data_from||d.data_to?esc((d.data_from||'?')+' → '+(d.data_to||'?')):'dates unknown')+'</span></div></div></div><div class="mxc"></div><div class="lnb" style="margin-top:12px"></div></section>';
    mixChart(M,el.querySelector('.mxc'),'domain');lineageBlock('dataset',d.id,el.querySelector('.lnb'))
  }).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(e.message)+'</div></section>'})}
function mixIndex(el){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return get('api/mixes').then(function(R){
    el.innerHTML='<section class="panel detail"><div class="dh"><div><h2>Data mixes <small style="font-weight:400;color:var(--mute)">every dataset with recorded components</small></h2><div class="sub"><span>'+R.length+' datasets, from <code>dataset_components</code>; bar colour = domain; click a bar or name for the full page</span></div></div></div><div style="display:flex;gap:10px;flex-wrap:wrap;font-size:11px;margin:6px 0">'+Object.keys(DCOL).map(function(k){return '<span><i style="display:inline-block;width:9px;height:9px;border-radius:2px;background:'+DCOL[k]+'"></i> '+k+'</span>'}).join('')+'</div>'+
    R.map(function(r){var T=r.top.filter(function(x){return x.share!=null}),sm=T.reduce(function(a,x){return a+x.share},0),den=Math.max(sm,100);
      return '<div style="display:grid;grid-template-columns:minmax(120px,300px) minmax(120px,1fr) 70px;gap:8px;align-items:center;margin:4px 0;font-size:12px"><a href="'+esc(Z.link('mix',r.id))+'">'+esc(r.name)+'</a>'+
      (T.length?'<div style="display:flex;height:16px;border-radius:4px;overflow:hidden;gap:1px;background:var(--soft)">'+T.map(function(x){return '<a href="'+esc(Z.link('mix',r.id))+'" title="'+esc(x.name+' '+pct(x.share))+'" style="width:'+(100*x.share/den).toFixed(2)+'%;background:'+DCOL[x.dom]+'"></a>'}).join('')+'</div>':'<span style="color:var(--na);font-style:italic">no shares recorded ('+r.n+' components'+(r.tok_sum?', tokens only':'')+')</span>')+'<span style="color:var(--mute)">'+r.n+' parts</span></div>'}).join('')+'</section>'
  }).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(e.message)+'</div></section>'})}
Z.view('mix',{title:'Data mix',nav:false,group:'datasets',render:mixView});
Z.view('mixes',{title:'Data mixes',nav:false,group:'datasets',render:function(el){return mixIndex(el)}});

/* ---------- pipeline steps ---------- */
function params(p){if(!p)return {};try{var o=JSON.parse(p);return o&&typeof o==='object'&&!Array.isArray(o)?o:{value:o}}catch(e){return {raw:p}}}
function pv(v){return typeof v==='object'?JSON.stringify(v):String(v)}
function stepView(el,arg){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  if(!arg)return get('api/steps').then(function(R){
    var mx=Math.max.apply(null,R.types.map(function(t){return t.n}));
    el.innerHTML='<section class="panel detail"><div class="dh"><div><h2>Pipeline steps <small style="font-weight:400;color:var(--mute)">how datasets are made</small></h2><div class="sub"><span>from <code>pipeline_steps</code>; click a step for the datasets using it, their settings and ablation evidence</span></div></div></div>'+
     R.types.filter(function(t){return t.n}).map(function(t){return '<div style="display:grid;grid-template-columns:150px 1fr 280px;gap:8px;align-items:center;margin:4px 0;font-size:12px"><a href="'+esc(Z.link('step',t.name))+'"><b>'+esc(t.name.replace(/_/g,' '))+'</b></a><span style="background:var(--soft);border-radius:3px;height:12px;display:block"><a href="'+esc(Z.link('step',t.name))+'" style="display:block;height:12px;border-radius:3px;background:var(--c1);width:'+(100*t.n/mx).toFixed(1)+'%" title="'+t.n+' steps"></a></span><span style="color:var(--mute)">'+t.n+' steps · '+t.datasets+' datasets · '+t.with_params+' with settings</span></div>'}).join('')+'</section>'});
  return get('api/step?type='+encodeURIComponent(arg)).then(function(S){var t=S.type,R=S.rows,keys={};
    R.forEach(function(r){r.p=params(r.params);Object.keys(r.p).forEach(function(k){keys[k]=(keys[k]||0)+1})});
    var K=Object.keys(keys).sort(function(a,b){return keys[b]-keys[a]}).slice(0,8),withp=R.filter(function(r){return Object.keys(r.p).length});
    var h='<section class="panel detail"><p class="mut" style="margin:0"><a href="'+esc(Z.link('steps'))+'">← All steps</a></p><div class="dh"><div><h2>'+esc(t.name.replace(/_/g,' '))+' <small style="font-weight:400;color:var(--mute)">'+esc(t.description||'')+' · phase '+esc(t.phase)+'</small></h2><div class="sub"><span>'+R.length+' steps in '+new Set(R.map(function(r){return r.dataset_id||('m'+r.model_id)})).size+' datasets/models</span></div></div></div>';
    if(S.tools.length){var mt=S.tools[0][1];h+='<h3 class="h3">Tools <small>'+S.tools.length+'</small></h3>'+S.tools.slice(0,12).map(function(x){return '<div style="display:grid;grid-template-columns:minmax(150px,340px) 1fr 30px;gap:6px;align-items:center;font-size:12px;margin:2px 0"><span>'+esc(x[0])+'</span><span style="background:var(--soft);height:10px;border-radius:3px"><span style="display:block;height:10px;border-radius:3px;background:var(--c2);width:'+(100*x[1]/mt)+'%"></span></span><span>'+x[1]+'</span></div>'}).join('')}
    h+='<h3 class="h3">Settings side by side <small>'+withp.length+' of '+R.length+' steps have recorded settings</small></h3>';
    h+=withp.length?'<div style="overflow-x:auto"><table class="ln-tbl"><thead><tr><th>Dataset</th><th>#</th><th>Tool</th>'+K.map(function(k){return '<th>'+esc(k)+'</th>'}).join('')+'<th class="r">Removed</th></tr></thead><tbody>'+withp.map(function(r){return '<tr><td>'+rowName(r)+'</td><td>'+r.step_order+'</td><td>'+esc(r.tool||'')+'</td>'+K.map(function(k){return '<td>'+(r.p[k]!=null?esc(pv(r.p[k]).slice(0,60)):'<span style="color:var(--na)">—</span>')+'</td>'}).join('')+'<td class="r">'+(r.removed_pct!=null?r.removed_pct+'%':'')+'</td></tr>'}).join('')+'</tbody></table></div>':'<div class="empty">No settings recorded for this step type.</div>';
    h+='<h3 class="h3">Datasets using it <small>'+R.length+'</small></h3><div style="overflow-x:auto"><table class="ln-tbl"><thead><tr><th>Dataset or model</th><th>#</th><th>Tool</th><th class="r">Tokens</th><th>Notes</th><th>Source</th></tr></thead><tbody>'+R.map(function(r){return '<tr><td>'+rowName(r)+'</td><td>'+r.step_order+'</td><td>'+esc(r.tool||'')+'</td><td class="r">'+(r.tokens_in||r.tokens_out?tok(r.tokens_in)+' → '+tok(r.tokens_out):'')+'</td><td>'+esc(r.notes.slice(0,140))+'</td><td>'+(r.url?Z.ext(r.url,'link'):'')+'</td></tr>'}).join('')+'</tbody></table></div>';
    h+='<h3 class="h3">Ablation evidence <small>within one paper\'s setup only</small></h3>';
    h+='<p style="font-size:12px;color:var(--mute);margin:0 0 4px">Datasets that use this step, scored in a paper table. Rank and delta compare a dataset only with the other variants of the same table, benchmark and model size, so different papers never mix. Delta = score minus the setup mean, points; averaged over benchmarks. This shows how well datasets that use the step do, not what the step alone causes, unless a before/after pair is listed.</p>';
    if(S.pairs.length)h+='<div style="font-weight:600;font-size:12px;margin:6px 0 2px">Before / after (a dataset and the dataset it was filtered or derived from, same paper table)</div><table class="ln-tbl"><thead><tr><th>Result</th><th>Before</th><th class="r">After</th><th class="r">Delta</th><th>Paper table</th></tr></thead><tbody>'+S.pairs.map(function(p){return '<tr><td><a href="'+esc(Z.link('dataset',p.child_id))+'">'+esc(p.child_name)+'</a> ('+esc(RELT[p.relation]||p.relation)+')</td><td><a href="'+esc(Z.link('dataset',p.parent_id))+'">'+esc(p.parent_name)+'</a> '+p.before.toFixed(1)+'</td><td class="r">'+p.after.toFixed(1)+'</td><td class="r" style="color:'+(p.delta>=0?'var(--c2)':'var(--c4)')+'"><b>'+(p.delta>=0?'+':'−')+Math.abs(p.delta).toFixed(1)+'</b> over '+p.n_bench+' benchmarks</td><td>'+Z.ext(p.url,(p.setup_ref||'table'))+'</td></tr>'}).join('')+'</tbody></table>';
    h+=S.evidence.length?'<div style="overflow-x:auto"><table class="ln-tbl"><thead><tr><th>Dataset</th><th>Variant in paper</th><th>Paper, table</th><th class="r">Rank / in setup</th><th class="r">Delta</th></tr></thead><tbody>'+S.evidence.slice(0,60).map(function(e){return '<tr><td><a href="'+esc(Z.link('dataset',e.dataset_id))+'">'+esc(e.dname)+'</a></td><td>'+esc(e.variant||'')+'</td><td>'+Z.ext(e.url,(e.paper||'').slice(0,50)+' · '+(e.setup_ref||'').slice(0,30))+'</td><td class="r">'+e.rank.toFixed(1)+' / '+e.n_in_setup+'</td><td class="r" style="color:'+(e.delta>=0?'var(--c2)':'var(--c4)')+'">'+(e.delta>=0?'+':'−')+Math.abs(e.delta).toFixed(1)+'</td></tr>'}).join('')+'</tbody></table></div>':'<div class="empty">No paper table scores a dataset that uses this step.</div>';
    el.innerHTML=h+'</section>'
  }).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(e.message)+'</div></section>'})}
function rowName(r){return r.dataset_id?'<a href="'+esc(Z.link('dataset',r.dataset_id))+'">'+esc(r.dname)+'</a>':r.slug?'<a href="'+esc(Z.link('model',r.slug))+'">'+esc(r.mname)+'</a>':UNK}
Z.view('step',{title:'Pipeline step',nav:false,group:'datasets',render:stepView});
Z.view('steps',{title:'Pipeline steps',nav:false,group:'datasets',render:function(el){return stepView(el,'')}});

/* ---------- hook into dataset and model pages ---------- */
function hook(name,fn){var v=Z.views().filter(function(x){return x.name===name})[0];if(!v)return;var r0=v.render;
  v.render=function(el,arg,P,rest){var out=r0.apply(this,arguments);return Promise.resolve(out).then(function(x){try{fn(el,arg,P,rest)}catch(e){console.error(e)}return x})}}
function slot(el,cls){var d=el.querySelector('#detail');if(!d)return null;var o=d.querySelector('.'+cls);if(o)o.remove();o=document.createElement('div');o.className=cls;d.appendChild(o);return o}
hook('dataset',function(el,arg){if(!arg)return;var a=slot(el,'lnx-mix'),b=slot(el,'lnx-lin');if(a)mixBlock(arg,a);if(b)lineageBlock('dataset',arg,b)});
hook('model',function(el,arg,P,rest){if(!arg||(rest&&rest!=='ov'))return;var b=slot(el,'lnx-lin');if(b)lineageBlock('model',arg,b)});
})();
