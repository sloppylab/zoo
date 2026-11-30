/* adoption.js: #/adoption (small multiples) and #/adoption/<feature> (detail). Share of newly released models per QUARTER that use each
   architecture / training / openness feature, over ALL registry models with a release date (open and closed).
   Per feature: has(m) and known(m). Share = has / known; models where the spec is not known are counted and shown (hatched), never guessed.
   Filters (URL): acc=open|closed (open = any open-weights class), size=<f.size value>|unknown, q=<quarter>, t=<trajectory>.
   Detectors come from Z.facet.feat (same as the feature and trends pages), so all pages agree. Pure logic is in Z.adoption for tests. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,A=Z.adopt,AD=Z.adoption={},FEWK=5,START='2023Q1';
function F(m){return Z.facet.feat(m)}
function cfg(m){var f=F(m);return f.heads!=null||f.hidden!=null||f.layers!=null}   /* a config was parsed */
function inA(m,vs){var a=F(m).attn;return vs.some(function(v){return a.indexOf(v)>=0})}
function attnKnown(m){return inA(m,['MHA','MQA','GQA','MLA'])}
function isMoe(m){return F(m).moe[0]==='yes'}
function posHas(m,vs){var p=F(m).pos;return vs.some(function(v){return p.indexOf(v)>=0})}
function tpp(m){var f=F(m),a=m.active||m.ptot;return f.tokens&&a?f.tokens/a:null}
function ratio(m){return m.ptot&&m.active?m.active/m.ptot:null}
var CLOSED='proprietary';
/* id, title, group, desc (how it is detected / what "known" means), known(m), has(m), concept [facet,value] (feature page) */
AD.FEATURES=[
 {id:'gqa',t:'Grouped-query attention',g:'Attention',c:['attn','GQA'],d:'1 < KV heads < query heads. Known: the config gives head counts (or MLA).',k:attnKnown,h:function(m){return inA(m,['GQA'])}},
 {id:'mqa',t:'Multi-query attention',g:'Attention',c:['attn','MQA'],d:'A single KV head. Known: head counts in the config.',k:attnKnown,h:function(m){return inA(m,['MQA'])}},
 {id:'mha',t:'Multi-head attention',g:'Attention',c:['attn','MHA'],d:'KV heads = query heads (the original Transformer). Known: head counts in the config.',k:attnKnown,h:function(m){return inA(m,['MHA'])}},
 {id:'mla',t:'Multi-head latent attention',g:'Attention',c:['attn','MLA'],d:'Low-rank latent KV cache (kv_lora_rank in the config), from DeepSeek-V2. Known: head counts in the config.',k:attnKnown,h:function(m){return inA(m,['MLA'])}},
 {id:'swa',t:'Sliding-window / local attention',g:'Attention',c:['attn','sliding window'],d:'Some layers attend to a local window only (sliding_window, layer types). Known: a config was parsed.',k:cfg,h:function(m){return inA(m,['sliding window'])}},
 {id:'ssm',t:'SSM / linear-attention hybrid',g:'Attention',c:['attn','SSM'],d:'Mamba / state-space layers, linear attention or Gated DeltaNet mixed with attention. Known: a config was parsed.',k:cfg,h:function(m){return inA(m,['SSM','linear hybrid','Gated DeltaNet'])}},
 {id:'moe',t:'Mixture of experts',g:'Feed-forward',c:['moe','yes'],d:'Routed experts in the FFN. Known: dense/MoE is recorded, or a config was parsed (a config without experts is dense).',k:function(m){return F(m).moe.length>0||cfg(m)},h:isMoe},
 {id:'moe64',t:'Fine-grained MoE (64+ routed experts)',g:'Feed-forward',d:'Among MoE models with a recorded expert count: 64 or more routed experts per layer.',k:function(m){return isMoe(m)&&F(m).experts!=null},h:function(m){return F(m).experts>=64}},
 {id:'moesparse',t:'Sparse MoE (active under 15% of total)',g:'Feed-forward',d:'Among MoE models with total and active parameters recorded: active / total below 15%.',k:function(m){return isMoe(m)&&ratio(m)!=null},h:function(m){return ratio(m)<0.15}},
 {id:'swiglu',t:'SiLU-gated MLP (SwiGLU)',g:'Feed-forward',c:['act','silu'],d:'Activation silu / swiglu. Known: the activation is recorded. GELU variants are the alternative (GeGLU cannot be told from plain GELU in configs).',k:function(m){return F(m).act.length>0},h:function(m){return F(m).act.some(function(a){return /silu|swiglu|situ/i.test(a)})}},
 {id:'gelu',t:'GELU MLP',g:'Feed-forward',c:['act','gelu'],d:'Activation gelu variants (GPT-2/BERT default, also Gemma GeGLU). Known: the activation is recorded.',k:function(m){return F(m).act.length>0},h:function(m){return F(m).act.some(function(a){return /gelu/i.test(a)})}},
 {id:'rope',t:'Rotary position embeddings (RoPE)',g:'Position and context',c:['pos','RoPE'],d:'rope_theta / partial rotary factor in the config. Known: a config was parsed (no RoPE = learned or ALiBi positions).',k:cfg,h:function(m){return posHas(m,['RoPE'])}},
 {id:'ropescale',t:'RoPE scaling (YaRN, LongRoPE, Llama 3, linear)',g:'Position and context',c:['pos','RoPE scaling'],d:'A rope_scaling block in the config. Known: a config was parsed.',k:cfg,h:function(m){return posHas(m,['YaRN','LongRoPE','Llama3 scaling','RoPE scaling'])}},
 {id:'nope',t:'NoPE layers',g:'Position and context',c:['pos','NoPE'],d:'Layers without position encoding. Known: a config was parsed.',k:cfg,h:function(m){return posHas(m,['NoPE'])}},
 {id:'ctx128',t:'Context of 128K or more',g:'Position and context',d:'Maximum context window recorded. Known: a context length is recorded (closed models included).',k:function(m){return m.ctx!=null},h:function(m){return m.ctx>=128000}},
 {id:'ctx1m',t:'Context of 1M or more',g:'Position and context',d:'Maximum context window of 1,000,000 tokens or more.',k:function(m){return m.ctx!=null},h:function(m){return m.ctx>=1e6}},
 {id:'rms',t:'RMSNorm (not LayerNorm)',g:'Normalisation and embeddings',c:['norm','RMSNorm'],d:'rms_norm_eps etc. in the config. Known: the normalisation kind is recorded.',k:function(m){return F(m).norm.length>0},h:function(m){return F(m).norm[0]==='RMSNorm'}},
 {id:'qknorm',t:'QK-norm',g:'Normalisation and embeddings',c:['qknorm','yes'],d:'Queries and keys are normalised. Detected from config switches and known model types only, so "no" means "no evidence". Known: a config was parsed.',k:cfg,h:function(m){return F(m).qknorm.length>0}},
 {id:'tied',t:'Tied input and output embeddings',g:'Normalisation and embeddings',c:['tie','tied'],d:'tie_word_embeddings. Known: the flag is recorded.',k:function(m){return F(m).tie.length>0},h:function(m){return F(m).tie[0]==='tied'}},
 {id:'v100',t:'Vocabulary of 100K or more',g:'Normalisation and embeddings',d:'vocab_size at least 100,000. Known: vocab size recorded.',k:function(m){return F(m).vocab!=null},h:function(m){return F(m).vocab>=1e5}},
 {id:'v200',t:'Vocabulary of 200K or more',g:'Normalisation and embeddings',d:'vocab_size at least 200,000. Known: vocab size recorded.',k:function(m){return F(m).vocab!=null},h:function(m){return F(m).vocab>=2e5}},
 {id:'mtp',t:'Multi-token prediction',g:'Training',c:['mtp','yes'],d:'MTP / next-n prediction layers in the config. Known: a config was parsed.',k:cfg,h:function(m){return F(m).mtp>0}},
 {id:'tpp100',t:'100+ training tokens per active parameter',g:'Training',d:'Overtrained relative to the Chinchilla ~20 tokens per parameter. Known: training tokens and a parameter count are recorded.',k:function(m){return tpp(m)!=null},h:function(m){return tpp(m)>=100}},
 {id:'tpp1000',t:'1000+ training tokens per active parameter',g:'Training',d:'Extreme overtraining for small models. Known: training tokens and a parameter count are recorded.',k:function(m){return tpp(m)!=null},h:function(m){return tpp(m)>=1000}},
 {id:'openw',t:'Open weights',g:'Openness',d:'Weights downloadable (any open class). Known: every model.',k:function(){return true},h:function(m){return m.cls!==CLOSED&&m.cls!=null}},
 {id:'osi',t:'OSI-approved licence',g:'Openness',d:'Licence kind recorded as OSI (Apache, MIT, ...). Known: a licence kind is recorded.',k:function(m){return !!m.lic_kind},h:function(m){return m.lic_kind==='osi'}},
 {id:'trueoss',t:'True open source (weights, data, code, recipe)',g:'Openness',d:'Registry class fully open. Known: every model.',k:function(){return true},h:function(m){return m.cls==='fully_open'}}];
AD.byId=function(id){return AD.FEATURES.filter(function(f){return f.id===id})[0]};
AD.quarter=function(rel){if(!rel||!/^\d{4}-\d{2}/.test(rel))return null;var m=+rel.slice(5,7);return rel.slice(0,4)+'Q'+Math.ceil(m/3)};
AD.qRange=function(q){var y=q.slice(0,4),n=+q.slice(5);var a=(n-1)*3+1,b=n*3;function p(x){return (x<10?'0':'')+x}return y+'-'+p(a)+'..'+y+'-'+p(b)};
AD.isOpen=function(m){return m.cls!=null&&m.cls!==CLOSED};
AD.sizeOf=function(m){var s=Z.facet.fields.size.get(m)[0];return s||'unknown'};
AD.pool=function(models,o){   /* models with a release quarter >= START, filtered */
  return models.filter(function(m){var q=AD.quarter(m.rel);if(!q||q<START)return false;
    if(o.acc==='open'&&!AD.isOpen(m))return false;if(o.acc==='closed'&&AD.isOpen(m))return false;
    if(o.size&&AD.sizeOf(m)!==o.size)return false;if(o.d==='exact'&&m.rel_approx)return false;return true})};
AD.series=function(f,pool){   /* {Q:[quarters], by:{q:{all,has,not,unk}}, sh:{q:%}, s:[shares of quarters with >=FEWK known]} */
  var by={};pool.forEach(function(m){var q=AD.quarter(m.rel),b=by[q]=by[q]||{all:[],has:[],not:[],unk:[]};b.all.push(m);
    var k=false,h=false;try{k=f.k(m)}catch(e){}try{h=f.h(m)}catch(e){}
    if(!k&&!h)b.unk.push(m);else(h?b.has:b.not).push(m)});   /* positive evidence makes the spec known even when the usual config keys are absent */
  var Q=Object.keys(by).sort(),sh={},s=[],first=null,peak=0;
  Q.forEach(function(q){var b=by[q],n=b.has.length+b.not.length;sh[q]=n?b.has.length/n*100:null;if(n>=FEWK){s.push(sh[q]);if(sh[q]>peak)peak=sh[q]}if(first==null&&b.has.length)first=q});
  return {Q:Q,by:by,sh:sh,s:s,t:A.trajectory(s),first:first,peak:peak,last:s.length?s[s.length-1]:null}};
/* all quarters from START to the latest, so empty ones show as gaps */
AD.allQ=function(pool){var mx=START;pool.forEach(function(m){var q=AD.quarter(m.rel);if(q>mx)mx=q});var o=[],y=+START.slice(0,4),n=1;
  while((y+'Q'+n)<=mx){o.push(y+'Q'+n);n++;if(n>4){n=1;y++}}return o};

function pct(v){return v==null?'·':v>=0.5?Math.round(v)+'%':v>0?'<1%':'0%'}
function qlab(q){return q.slice(2,4)+'Q'+q.slice(5)}
function link(id,o){var p={};['acc','size','d','q','t'].forEach(function(k){if(o&&o[k])p[k]=o[k]});return Z.link('adoption',id||'',p)}
function chip(on,href,t,title){return '<a class="chip" href="'+esc(href)+'" aria-pressed="'+on+'" title="'+esc(title||'')+'" style="text-decoration:none">'+t+'</a>'}
function filters(o,id,cnt){cnt=cnt||0;
  var h='<section class="panel" style="margin-top:10px;display:flex;flex-direction:column;gap:8px">';
  function set(k,v){var p=Object.assign({},o);p[k]=v;if(k!=='q')p.q='';return link(id,p)}
  h+='<div class="chips"><b style="font-size:12px;align-self:center;width:70px">Access</b>'+
    chip(!o.acc,set('acc',''),'All')+chip(o.acc==='open',set('acc','open'),'Open weights','Any open class: fully open, open science, open weights')+chip(o.acc==='closed',set('acc','closed'),'Closed','Proprietary / API only')+'</div>';
  h+='<div class="chips"><b style="font-size:12px;align-self:center;width:70px">Size</b>'+chip(!o.size,set('size',''),'All')+
    Z.facet.SIZES.map(function(z){return chip(o.size===z[0],set('size',z[0]),esc(z[1]))}).join('')+chip(o.size==='unknown',set('size','unknown'),'size unknown','Total parameters not recorded (mostly closed models)')+'</div>';
  h+='<div class="chips"><b style="font-size:12px;align-self:center;width:70px">Dates</b>'+chip(!o.d,set('d',''),'All')+chip(o.d==='exact',set('d','exact'),'Exact only','Drop models whose release date is approximate (month-level estimate); '+cnt+' in the registry')+'</div>';
  return h+'</section>'}

/* ---------- overview card: bar sparkline per quarter ---------- */
function spark(f,S,Qs,o){
  var W=250,H=64,L=0,B=10,T=2,bw=W/Qs.length,s='<svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="'+esc(f.t)+': share per quarter" style="width:100%;height:auto;display:block">';
  s+='<line x1="0" x2="'+W+'" y1="'+(T+(H-T-B)*0.5)+'" y2="'+(T+(H-T-B)*0.5)+'" stroke="var(--line)" stroke-dasharray="2 3"/>';
  Qs.forEach(function(q,i){
    var b=S.by[q],x=i*bw;if(!b)return;var n=b.has.length+b.not.length,v=S.sh[q];
    var tip=q+': '+b.has.length+' of '+n+' known ('+pct(v)+'); '+b.unk.length+' unknown of '+b.all.length+' released';
    if(n){var h=(H-T-B)*v/100,few=n<FEWK;
      s+='<a href="'+esc(link(f.id,Object.assign({},o,{q:q})))+'"><rect x="'+(x+1).toFixed(1)+'" y="'+(H-B-h).toFixed(1)+'" width="'+Math.max(1,bw-2).toFixed(1)+'" height="'+Math.max(h,1).toFixed(1)+'" fill="var(--c1)"'+(few?' opacity=".35"':'')+'><title>'+esc(tip)+'</title></rect></a>'}
    else s+='<a href="'+esc(link(f.id,Object.assign({},o,{q:q})))+'"><rect x="'+(x+1).toFixed(1)+'" y="'+(H-B-2)+'" width="'+Math.max(1,bw-2).toFixed(1)+'" height="2" fill="var(--mute)" opacity=".5"><title>'+esc(tip)+'</title></rect></a>';
    if(i%4===0)s+='<text x="'+(x+bw/2).toFixed(1)+'" y="'+(H-1)+'" font-size="8" fill="var(--mute)" text-anchor="middle">'+q.slice(2,4)+'</text>'});
  return s+'</svg>'}
function card(f,S,Qs,o){
  var T=A.TRAJ[S.t]||A.TRAJ.none,lq=null;S.Q.forEach(function(q){var b=S.by[q];if(b.has.length+b.not.length>=FEWK)lq=q});
  var b=lq?S.by[lq]:null,nk=b?b.has.length+b.not.length:0,tot=0,unk=0;S.Q.forEach(function(q){tot+=S.by[q].all.length;unk+=S.by[q].unk.length});
  return '<div class="panel" style="padding:10px;display:flex;flex-direction:column;gap:4px;min-width:0">'+
    '<div style="display:flex;justify-content:space-between;gap:6px;align-items:baseline"><a href="'+esc(link(f.id,o))+'" style="font-weight:600;font-size:13px;line-height:1.25">'+esc(f.t)+'</a>'+
    '<span title="'+esc(T[2])+'" style="color:'+T[1]+';font-weight:600;font-size:11px;white-space:nowrap">'+T[0]+'</span></div>'+
    spark(f,S,Qs,o)+
    '<div style="font-size:12px;color:var(--mute)">'+(lq?'<b style="color:var(--fg)">'+pct(S.sh[lq])+'</b> in '+esc(lq)+' <small>('+b.has.length+' of '+nk+')</small>':'too few known')+
    ' · peak '+pct(S.peak)+(S.first?' · first '+esc(S.first):'')+'</div>'+
    '<div style="font-size:11px;color:var(--mute)">'+(tot-unk)+' known, <span title="Spec not recorded for these models; counted, never guessed">'+unk+' unknown</span> of '+tot+
    (f.c?' · <a href="'+esc(Z.featLink(f.c[0],f.c[1]))+'" title="Concept page: paper, config keys, models">concept</a>':'')+'</div></div>'}

function overview(el,o,models){
  var pool=AD.pool(models,o),Qs=AD.allQ(pool),rows=AD.FEATURES.map(function(f){return {f:f,S:AD.series(f,pool)}}),cnt={};
  rows.forEach(function(r){cnt[r.S.t]=(cnt[r.S.t]||0)+1});
  var h='<div class="dh"><div><h2>Adoption <small style="font-weight:400;color:var(--mute)">share of newly released models per quarter that use each feature</small></h2>'+
    '<div class="sub"><span>'+pool.length+' models released '+esc(START)+' to '+esc(Qs[Qs.length-1]||'')+'</span><span>'+AD.FEATURES.length+' features</span>'+
    A.ORDER.filter(function(k){return cnt[k]}).map(function(k){return '<span style="color:'+A.TRAJ[k][1]+'">'+cnt[k]+' '+A.TRAJ[k][0].toLowerCase()+'</span>'}).join('')+'</div></div></div>';
  h+=filters(o,'',models.filter(function(m){return m.rel_approx}).length);
  h+='<section class="panel" style="margin-top:10px"><div class="chips"><b style="font-size:12px;align-self:center;width:70px">Trend</b>'+chip(!o.t,link('',Object.assign({},o,{t:''})),'All')+
    A.ORDER.filter(function(k){return cnt[k]}).map(function(k){return chip(o.t===k,link('',Object.assign({},o,{t:k})),A.TRAJ[k][0]+' <small>'+cnt[k]+'</small>',A.TRAJ[k][2])}).join('')+'</div></section>';
  var groups=[];AD.FEATURES.forEach(function(f){if(groups.indexOf(f.g)<0)groups.push(f.g)});
  groups.forEach(function(g){
    var rs=rows.filter(function(r){return r.f.g===g&&(!o.t||r.S.t===o.t)});if(!rs.length)return;
    h+='<h3 class="h3" style="margin:14px 0 6px">'+esc(g)+'</h3><div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(250px,1fr));gap:10px">'+
      rs.map(function(r){return card(r.f,r.S,Qs,o)}).join('')+'</div>'});
  h+='<p style="font-size:12px;color:var(--mute);margin:12px 0 0;max-width:110ch">Each bar: share of models released in that quarter that have the feature, among models where the spec is known (click for the models). Faded bars: fewer than '+FEWK+
    ' known models, noisy. Models with an unknown spec are counted on each card and listed on the detail page; they are never assumed to lack the feature. Trend uses quarters with at least '+FEWK+
    ' known models. The sample is the registry (open models that publish configs dominate), not the whole field. See also <a href="'+esc(Z.link('trends'))+'">Trends</a> (half-year table of the same ideas).</p>';
  el.innerHTML=h}

/* ---------- detail ---------- */
function detailChart(f,S,Qs,o){
  var W=760,H=250,L=34,R=4,T=18,UB=34,B=16,iw=W-L-R,bw=iw/Qs.length,ph=H-T-UB-B,base=T+ph;
  var s='<svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="'+esc(f.t)+': known share per quarter, with unknown counts" style="width:100%;max-width:'+W+'px;height:auto">'+
    '<defs><pattern id="adh" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="5" height="5" fill="none"/><line x1="0" y1="0" x2="0" y2="5" stroke="var(--mute)" stroke-width="2"/></pattern></defs>';
  [0,50,100].forEach(function(v){var y=T+ph*(1-v/100);s+='<line x1="'+L+'" x2="'+(W-R)+'" y1="'+y+'" y2="'+y+'" stroke="var(--line)"/><text x="'+(L-4)+'" y="'+(y+3)+'" font-size="9" text-anchor="end" fill="var(--mute)">'+v+'%</text>'});
  var maxU=1;Qs.forEach(function(q){var b=S.by[q];if(b&&b.unk.length>maxU)maxU=b.unk.length});
  Qs.forEach(function(q,i){
    var b=S.by[q],x=L+i*bw,sel=o.q===q;if(!b)return;
    var n=b.has.length+b.not.length,href=link(f.id,Object.assign({},o,{q:q})),few=n<FEWK;
    var tip=q+': '+b.has.length+' have it, '+b.not.length+' do not, '+b.unk.length+' unknown ('+b.all.length+' released)';
    s+='<a href="'+esc(href)+'"><title>'+esc(tip)+'</title>';
    if(sel)s+='<rect x="'+(x).toFixed(1)+'" y="'+(T-12)+'" width="'+bw.toFixed(1)+'" height="'+(H-T+12-4)+'" fill="var(--c1)" opacity=".10"/>';
    if(n){var hh=ph*b.has.length/n,nh=ph-hh,op=few?' opacity=".35"':'';
      s+='<rect x="'+(x+1.5).toFixed(1)+'" y="'+T+'" width="'+Math.max(1,bw-3).toFixed(1)+'" height="'+nh.toFixed(1)+'" fill="var(--line)"'+op+'/>'+
         '<rect x="'+(x+1.5).toFixed(1)+'" y="'+(T+nh).toFixed(1)+'" width="'+Math.max(1,bw-3).toFixed(1)+'" height="'+hh.toFixed(1)+'" fill="var(--c1)"'+op+'/>';
      s+='<text x="'+(x+bw/2).toFixed(1)+'" y="'+(T-5)+'" font-size="8" text-anchor="middle" fill="var(--mute)">'+Math.round(S.sh[q])+'</text>'}
    var uh=b.unk.length?Math.max(2,UB*b.unk.length/maxU):0;
    if(uh)s+='<rect x="'+(x+1.5).toFixed(1)+'" y="'+(base+4)+'" width="'+Math.max(1,bw-3).toFixed(1)+'" height="'+uh.toFixed(1)+'" fill="url(#adh)" stroke="var(--mute)" stroke-width=".6"/>';
    s+='<text x="'+(x+bw/2).toFixed(1)+'" y="'+(H-3)+'" font-size="8" text-anchor="middle" fill="var(--mute)">'+qlab(q)+'</text></a>'});
  s+='<text x="'+L+'" y="'+(base+UB+2)+'" font-size="8" fill="var(--mute)"></text>';
  return s+'</svg>'}
function mrow(m){
  var c=Z.CLS[m.cls]||[m.cls||'?'];
  return '<tr><td><a href="'+esc(Z.link('model',m.slug))+'">'+esc(m.slug)+'</a></td><td>'+esc((m.org||'').split(/[(\/,]/)[0])+'</td><td>'+esc(m.rel||'')+(m.rel_approx?' <span title="Approximate release date" style="color:var(--mute)">~</span>':'')+'</td><td class="r">'+(m.ptot?Z.facet.fields.params.fmt(m.ptot):'·')+'</td><td>'+esc(c[0])+'</td></tr>'}
function mlist(title,ms,col,open){
  if(!ms.length)return '<details style="margin:4px 0"><summary style="color:var(--mute)">'+esc(title)+': none</summary></details>';
  return '<details'+(open?' open':'')+' style="margin:4px 0"><summary><b style="color:'+col+'">'+esc(title)+'</b> <small style="color:var(--mute)">'+ms.length+'</small></summary>'+
    Z.tbl(['Model','Organization','Released','>Total','Openness'],ms.slice().sort(function(a,b){return (a.rel||'').localeCompare(b.rel||'')}).map(mrow))+'</details>'}
function detail(el,o,models,id){
  var f=AD.byId(id);if(!f){el.innerHTML='<div class="empty">Unknown feature. <a href="'+esc(link('',{}))+'">All features</a></div>';return}
  var pool=AD.pool(models,o),Qs=AD.allQ(pool),S=AD.series(f,pool),T=A.TRAJ[S.t]||A.TRAJ.none,tot=pool.length,unk=0,has=0,not=0;
  S.Q.forEach(function(q){var b=S.by[q];unk+=b.unk.length;has+=b.has.length;not+=b.not.length});
  var h='<div class="dh"><div><h2><a href="'+esc(link('',{}))+'" style="font-weight:400;color:var(--mute)">Adoption</a> / '+esc(f.t)+'</h2><div class="sub">'+
    '<span style="color:'+T[1]+';font-weight:600" title="'+esc(T[2])+'">'+T[0]+'</span><span>'+has+' have it, '+not+' do not, '+unk+' unknown, of '+tot+' released since '+esc(START)+'</span>'+
    (S.first?'<span>first seen '+esc(S.first)+'</span>':'')+(S.peak?'<span>peak '+pct(S.peak)+'</span>':'')+
    (f.c?'<span><a href="'+esc(Z.featLink(f.c[0],f.c[1]))+'">Concept page</a></span>':'')+
    '<span><a href="'+esc(Z.link('models','',{'f.rel':START.slice(0,4)+'-01..'}))+'">Models list</a></span></div></div></div>';
  h+='<section class="panel" style="margin-top:10px"><p style="margin:0;max-width:110ch;font-size:13px">'+esc(f.d)+'</p></section>';
  h+=filters(o,id,models.filter(function(m){return m.rel_approx}).length);
  h+='<section class="panel" style="margin-top:10px"><h3 class="h3">Share per quarter <small>bar = known models: <span style="color:var(--c1)">have it</span> (bottom), <span style="color:var(--mute)">do not</span> (top); number above = % with it; hatched below = unknown spec (count scaled); click a quarter</small></h3>'+detailChart(f,S,Qs,o)+'</section>';
  /* quarter table */
  var rows=Qs.slice().reverse().map(function(q){var b=S.by[q];if(!b)return '<tr style="color:var(--mute)"><td>'+esc(q)+'</td><td class="r">0</td><td class="r">·</td><td class="r">·</td><td class="r">·</td><td class="r">·</td><td class="r">·</td></tr>';
    var n=b.has.length+b.not.length;
    return '<tr'+(o.q===q?' style="background:color-mix(in srgb, var(--c1) 12%, transparent)"':'')+'><td><a href="'+esc(link(id,Object.assign({},o,{q:q})))+'">'+esc(q)+'</a></td><td class="r">'+b.all.length+'</td><td class="r">'+n+'</td>'+
      '<td class="r">'+b.has.length+'</td><td class="r">'+b.not.length+'</td><td class="r" style="color:var(--mute)">'+b.unk.length+'</td><td class="r"><b>'+(n?pct(S.sh[q]):'·')+'</b>'+(n&&n<FEWK?' <small style="color:var(--mute)">few</small>':'')+'</td></tr>'}).join('');
  h+='<section class="panel" style="margin-top:10px"><h3 class="h3">Per quarter <small>released = known + unknown; share = have / known</small></h3><div class="tw"><table><thead><tr><th>Quarter</th><th class="r">Released</th><th class="r">Known</th><th class="r">Have it</th><th class="r">Do not</th><th class="r">Unknown</th><th class="r">Share</th></tr></thead><tbody>'+rows+'</tbody></table></div></section>';
  /* models of the selected quarter, default latest quarter with data */
  var q=o.q&&S.by[o.q]?o.q:S.Q[S.Q.length-1],b=q?S.by[q]:null;
  if(b){h+='<section class="panel" style="margin-top:10px"><h3 class="h3">Models released in '+esc(q)+' <small>'+b.all.length+' · <a href="'+esc(Z.link('models','',{'f.rel':AD.qRange(q)}))+'">open in the Models list</a>'+(o.q?' · <a href="'+esc(link(id,Object.assign({},o,{q:''})))+'">latest quarter</a>':'')+'</small></h3>'+
    mlist('Have it',b.has,'var(--c1)',true)+mlist('Do not have it',b.not,'var(--fg)',true)+mlist('Spec unknown',b.unk,'var(--mute)',false)+'</section>'}
  var others=AD.FEATURES.filter(function(x){return x.g===f.g&&x.id!==id});
  if(others.length)h+='<section class="panel" style="margin-top:10px"><h3 class="h3">Other '+esc(f.g.toLowerCase())+' features</h3><div class="chips">'+others.map(function(x){return '<a class="fl vchip" href="'+esc(link(x.id,o))+'">'+esc(x.t)+'</a>'}).join('')+'</div></section>';
  el.innerHTML=h}

function render(el,arg,params){
  params=params||{};
  var o={acc:params.acc==='open'||params.acc==='closed'?params.acc:'',size:params.size||'',d:params.d==='exact'?'exact':'',q:params.q||'',t:params.t||''};
  return Z.data.catalog().then(function(c){var ms=c.models;if(arg)detail(el,o,ms,arg);else overview(el,o,ms)})}
Z.view('adoption',{title:'Adoption',group:'models',render:render});
})();
