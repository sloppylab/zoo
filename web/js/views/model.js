/* model.js: model detail renderer. Z.renderModel(el, slug, tab) fills el with the header, tab bar and the tab body.
   Tabs: ov spec price comp open train data pipe bench code. Tab and slug are in the URL: #/model/<slug>/<tab>. */
(function(){
var Z=window.Z,esc=Z.esc,$=Z.$,num=Z.fmt.params,link=Z.ext,dash=Z.dash,pill=Z.pill,tbl=Z.tbl,cls=Z.cls,verdict=Z.verdict,pipeHtml=Z.pipeHtml,divRow=Z.divRow;
var CAT=null,DS={},DIV=null,FA=Z.facet;
var FACTF={architecture_class:'class',paradigm:'paradigm',model_type:'mtype',is_moe:'moe',is_multimodal:'mm',params_total:'params',params_active:'active',context_length:'ctx',release_date:'rel',access_type:'access',openness_class:'cls',license_kind:'lick',license_tag:'lic'};
function reqComps(){return CAT.components.filter(function(c){return c.req})}
var TABS=[['ov','Overview'],['spec','Specs'],['price','Pricing & serving'],['comp','Compute'],['open','Openness'],['train','Training'],['data','Datasets'],['lang','Languages'],['pipe','Pipelines'],['bench','Benchmarks'],['code','Code & papers']];
Z.MODEL_TABS=TABS;
Z.renderModel=function(el,slug,tab){
  tab=tab||'ov';
  return Promise.all([Z.data.catalog(),Z.data.datasets(),tab==='bench'?Z.data.divergence():null]).then(function(a){
    CAT=a[0];DS=a[1];DIV=a[2];
    var m=CAT.models.filter(function(x){return x.slug===slug})[0];
    if(!m){el.innerHTML='<div class="empty">Pick a model.</div>';return}
    draw(el,m,tab);
  });
};
function draw(el,m,tab){
  var v=verdict(m),dsN=m.ds.length,pipeN=0;
  m.ds.forEach(function(d){var x=DS[d.dataset_id];if(x&&x.pipe.length)pipeN++});
  var cov=[['params',m.params_n=m.params.length],['API offerings',m.api.length],['stages',m.stages.length],['datasets',dsN],['with pipeline',pipeN],['benchmark results',m.evals.length],['code repos',m.code.length],['papers',m.papers.length]];
  var tabs=TABS;
  var why=m.blockers?'Blocked by: '+m.blockers.split(',').join(', '):(m.unchecked?'Needs a check: '+m.unchecked.split(',').join(', '):'');
  el.innerHTML='<div class="dh"><div><h2>'+esc(m.slug)+'</h2><div class="sub"><span>'+(m.org?FA.a('org',m.org.split(/[(\/,]/)[0].trim(),m.org):'')+'</span><span>'+(m.rel?FA.a('rel',m.rel,m.rel):'')+'</span><span>'+(m.lic?FA.a('lic',m.lic):'license ?')+'</span>'+(m.ptot?'<span>'+FA.a('params',m.ptot,Z.fmt.big(m.ptot)+' params',{title:Z.group(m.ptot)+' parameters. Show models of a similar size'})+(m.active?' ('+FA.a('active',m.active,Z.fmt.big(m.active)+' active',{title:Z.group(m.active)+' parameters used per token'})+')':'')+'</span>':'')+(m.variant?'<span>'+esc(m.variant)+'</span>':'')+(m.card?'<span>'+link(m.card,'model card')+'</span>':'')+'</div></div><div style="text-align:right"><span class="verdict '+cls(m).c+'" title="'+esc(cls(m).d)+'">'+cls(m).t+'</span>'+(m.gated?' <span class="pill p-na" title="HF requires accepting terms or approval">gated</span>':'')+'<div style="margin-top:4px;font-size:12px;color:var(--mute)">audit: '+v.t+'</div>'+(m.audited?'<div class="mono" style="margin-top:4px;color:var(--mute)">'+m.n_open+' of '+m.n_req+' required open</div>':'')+'</div></div>'+
  (m.cls_why?'<div class="note"><b>'+esc(cls(m).t)+':</b> '+esc(m.cls_why)+(m.lic_tag?' · license tag <span class="mono">'+esc(m.lic_tag)+'</span>':'')+'</div>':'')+(why&&m.audited?'<div class="note">'+esc(why)+'</div>':'')+(v.k==='api'?'<div class="note">Closed model reachable only through an API: no weights, data or training code are public.</div>':(!m.audited?'<div class="note">This model only has weights and license recorded. Its data, code and recipe have not been audited yet.</div>':''))+
  '<div class="cov">'+cov.map(function(c){return '<span class="'+(c[1]?'':'z')+'"><b class="mono">'+c[1]+'</b> '+c[0]+'</span>'}).join('')+'</div>'+
  '<div class="tabs" role="tablist">'+tabs.map(function(t){return '<button data-t="'+t[0]+'" aria-pressed="'+(tab===t[0])+'">'+t[1]+'</button>'}).join('')+'</div><div id="tab"></div>';
  el.querySelectorAll('.tabs button').forEach(function(b){b.onclick=function(){var P=Z.params().params;Z.go('model',m.slug+(b.dataset.t==='ov'?'':'/'+b.dataset.t),P)}});
  var T=$('#tab',el);
  if(tab==='ov')T.innerHTML=tabOv(m);else if(tab==='spec')T.innerHTML=tabSpec(m);else if(tab==='price')T.innerHTML=tabPrice(m);else if(tab==='comp')T.innerHTML=tabComp(m);else if(tab==='open')T.innerHTML=tabOpen(m);else if(tab==='train')T.innerHTML=tabTrain(m);else if(tab==='data')T.innerHTML=tabData(m);
  else if(tab==='lang'){T.innerHTML='<div></div>';Z.langModel(T.firstChild,m)}
  else if(tab==='pipe')T.innerHTML=tabPipe(m);else if(tab==='bench')T.innerHTML=tabBench(m);else T.innerHTML=tabCode(m);
  T.querySelectorAll('[data-ds]').forEach(function(b){b.onclick=function(){Z.go('dataset',b.dataset.ds)}});
}
var FL={name:['Name','Display name'],slug:['Registry id','Slug used in URLs and the compare tray'],series:['Series',''],variant:['Variant',''],status:['Registry status','active = tracked; deprecated = kept for history'],description:['Description',''],
  params_total:['Total parameters','All weights, including every expert'],params_active:['Active parameters per token','Weights actually used to produce one token (MoE: only the selected experts)'],context_length:['Context window','Longest input the model is documented to accept, in tokens'],
  architecture_class:['Architecture class','dense, moe or hybrid (attention mixed with linear / SSM layers)'],paradigm:['Paradigm','decoder-only, encoder-decoder, …'],model_type:['Hugging Face model type','model_type in config.json'],
  is_moe:['Mixture of experts','Each token uses only a few of many expert sub-networks'],is_multimodal:['Multimodal','Accepts images (or audio / video) as well as text'],
  release_date:['Released','Date the weights were first published'],api_release_date:['API release','Date it became available through an API'],knowledge_cutoff:['Knowledge cutoff','Latest date of training data'],hf_last_modified:['Hugging Face last updated','When the HF repo was last changed'],
  access_type:['Access','open weights = downloadable; API only = hosted only'],openness_class:['Openness class','Registry grade, from weights-only up to fully open'],openness_reason:['Why this class',''],license_kind:['License kind','OSI = open-source licence; restricted / non-commercial = custom terms'],license_tag:['License','License identifier from the model card'],gated:['Gated download','Hugging Face asks you to accept terms or get approval before download'],
  model_card_url:['Model card',''],repo_url:['Repository','']};
var FG=[['Identity',['name','slug','series','variant','status','description']],['Size and shape',['params_total','params_active','context_length','architecture_class','paradigm','model_type','is_moe','is_multimodal']],['Release',['release_date','api_release_date','knowledge_cutoff','hf_last_modified']],['Access and license',['access_type','openness_class','license_kind','license_tag','gated','openness_reason']],['Links',['model_card_url','repo_url']]];
function factVal(k,raw,m){
  if(/^https?:/.test(String(raw)))return link(raw);
  if(k==='params_total'||k==='params_active')return FA.a(FACTF[k],raw,Z.fmt.big(raw),{title:Z.group(raw)+' parameters. Show models of a similar size'});
  if(k==='context_length')return FA.a('ctx',raw,Z.group(raw)+' tokens',{title:'Show models with at least this context'});
  if(k==='is_moe'||k==='is_multimodal')return FA.a(FACTF[k],raw?'yes':'no',raw?'yes':'no');
  if(k==='gated')return raw?'yes':'no';
  if(k==='access_type')return FA.a('access',raw,Z.lab(raw),{title:'Show models with this access'});
  if(k==='openness_class')return FA.a('cls',raw,Z.lab(raw),{title:Z.cls({cls:raw}).d});
  if(k==='release_date')return FA.a('rel',raw,Z.fmt.date(raw))+' <small class="mute">'+esc(Z.fmt.ago(raw))+'</small>';
  if(k==='hf_last_modified'||k==='api_release_date'||k==='knowledge_cutoff')return esc(Z.fmt.date(raw))+(k==='hf_last_modified'?' <small class="mute">'+esc(Z.fmt.ago(raw))+'</small>':'');
  if(FACTF[k])return FA.a(FACTF[k],raw,/^[a-z0-9_]+$/.test(String(raw))?Z.lab(raw):String(raw));
  return esc(String(raw));
}
function tabOv(m){
  var f=m.facts,h='<h3 class="h3">Facts <small>every populated field of the model record; hover a label for the raw field name</small></h3>',seen={};
  FG.forEach(function(g){var ks=g[1].filter(function(k){return f[k]!=null&&f[k]!==''});ks.forEach(function(k){seen[k]=1});if(!ks.length)return;
    h+='<div class="kvh">'+g[0]+'</div><div class="kv">'+ks.map(function(k){var d=FL[k]||[Z.lab(k),''];
      return '<div'+(k==='description'||k==='openness_reason'||/_url$/.test(k)?' class="wide"':'')+'><small title="'+esc(k+(d[1]?': '+d[1]:''))+'">'+esc(d[0])+'</small><span>'+factVal(k,f[k],m)+'</span></div>'}).join('')+'</div>'});
  var rest=Object.keys(f).filter(function(k){return !seen[k]&&f[k]!=null});
  if(rest.length)h+='<div class="kvh">Other</div><div class="kv">'+rest.map(function(k){var v=Z.val(f[k],k);return '<div><small title="'+esc(k)+'">'+esc(Z.lab(k))+'</small><span>'+(v?v.html:Z.na())+'</span></div>'}).join('')+'</div>';
  h+='</div>';
  if(m.tags.length)h+='<p>'+m.tags.map(function(t){return '<span class="pill p-na">'+esc(t)+'</span>'}).join(' ')+'</p>';
  h+='<h3 class="h3">Relations <small>'+m.relations.length+'</small></h3>'+tbl(['Direction','Model','Relation'],m.relations.map(function(r){return '<tr><td>'+esc(r.dir)+'</td><td>'+esc(r.slug)+'</td><td>'+esc(r.relation)+'</td></tr>'}),'No parent or child models recorded: the registry does not list this model as a fine-tune, distillation or merge of another model, nor as a base of one.');
  h+='<h3 class="h3">Identifiers <small>'+m.extid.length+'</small></h3>'+tbl(['Source','Id','Link'],m.extid.map(function(e){return '<tr><td>'+esc(e.src)+'</td><td class="mono">'+esc(e.external_id)+'</td><td>'+link(e.url)+'</td></tr>'}),'No external ids recorded (Hugging Face, OpenRouter, ...). The model may be known only through its registry name.');
  h+='<h3 class="h3">Aliases in other sources <small>'+m.alias.length+' names used by leaderboards</small></h3>'+tbl(['Alias','Effort','Checkpoint','Source'],m.alias.map(function(a){return '<tr><td class="mono">'+esc(a.alias)+'</td><td>'+dash(a.eff)+'</td><td>'+dash(a.checkpoint)+'</td><td>'+dash(a.src)+'</td></tr>'}),'No alternative names recorded: no leaderboard entry has been matched to this model under a different name.');
  return h;
}
function pvalCell(p){
  var v=Z.val(p.val,p.key,p.unit);if(!v)return Z.na();
  var u=p.unit==='tokens'?' <small class="mute">tokens</small>':'';
  var tip='Show models with '+Z.keyLabel(p.key).t.toLowerCase()+' = '+v.text+(v.exact?' ('+v.exact+')':'');
  var h=FA.a('p.'+p.key,p.val,v.html,{html:true,title:tip});
  return (v.title?'<span title="'+esc(v.title)+'">'+h+'</span>':h)+u}
function scenario(sc){try{var o=JSON.parse(sc),a=[];if(o.hw)a.push(String(o.hw).replace(/^(\d+)x /,'$1× '));if(o.B!=null)a.push('batch '+o.B);if(o.ctx!=null)a.push('context '+Z.group(o.ctx)+' tokens');return a.join(' · ')||sc}catch(e){return sc}}
var BASIS_TIP={reported:'Stated by the vendor (here: GPU-hours times a price), not estimated by us.',estimated:'Our estimate from parameters and tokens (6ND plus attention and MTP terms, calibrated on DeepSeek-V3). The vendor did not state it.',epoch:'Taken from the Epoch AI database of notable models; the method column says how Epoch derived it.'};
function engramHtml(m){
  var e=FA.eng(m);if(!e.has)return '';
  var r=[['Engram','<span class="pill p-na">yes</span> '+FA.chip('engram','yes','has Engram')],
    ['Layers',e.layers.length?e.layers.map(function(x){return FA.chip('englayer',String(x),'layer '+x)}).join(''):'—'],
    ['Max n-gram',e.ngram!=null?FA.a('engngram',e.ngram):'—'],['Heads',e.heads!=null?FA.a('engheads',e.heads):'—'],
    ['Hash vocabulary',e.hash!=null?FA.a('enghash',e.hash,Z.bigHtml(e.hash),{html:true}):'—'],['Table dimension',e.dim!=null?FA.a('engdim',e.dim):'—'],
    ['Compressed vocabulary',e.cvocab!=null?FA.a('engcvocab',e.cvocab,Z.group(e.cvocab)):'—'],
    ['Lookup-table parameters',e.tbl?FA.a('engparams',e.tbl,Z.fmt.big(e.tbl)):'—'],
    ['Share of total parameters',e.share!=null?FA.a('engshare',e.share,Z.fmt.pct(e.share,e.share<10?1:0))+'<div class="ib" aria-hidden="true"><i style="width:'+Math.max(2,e.share).toFixed(1)+'%;background:var(--c1)"></i></div>':'—']];
  return '<h3 class="h3">Memory: Engram (n-gram lookup)</h3><div class="note" style="margin:6px 0">Hash-addressed n-gram memory: looked up per token, not counted in active params.</div>'+tbl(['Property','>Value'],r.map(function(x){return '<tr><td>'+x[0]+'</td><td class="num" style="font-family:inherit;font-size:inherit">'+x[1]+'</td></tr>'}));
}
function tabSpec(m){
  var h=engramHtml(m)+'<h3 class="h3">Architecture parameters <small>'+m.params.length+'</small></h3>';
  var G={};m.params.forEach(function(p){(G[p.section||'other']=G[p.section||'other']||[]).push(p)});
  if(!m.params.length)h+='<div class="empty">No architecture parameters recorded (closed model, or config not published).</div>';
  Object.keys(G).forEach(function(s){h+='<h3 class="h3 sec">'+esc(Z.title(s))+' <small>'+G[s].length+'</small></h3>'+tbl(['Parameter','Value','Stage',''],G[s].map(function(p){return '<tr><td>'+Z.keyHtml(p.key)+'</td><td class="pv">'+pvalCell(p)+'</td><td>'+(p.stage?esc(Z.lab(p.stage)):'')+'</td><td>'+(p.comp?'<span class="pill p-na" title="computed by the registry from other fields, not read from the config">computed</span>':'')+'</td></tr>'})).replace('<table>','<table class="pt">')});
  h+='<h3 class="h3">Layer layout <small>'+m.layers.reduce(function(a,l){return a+l.n},0)+' layers</small></h3>'+tbl(['Stack','Block','Attention scope','FFN','Layers','Experts','Top-k','Window'],m.layers.map(function(l){return '<tr><td>'+dash(l.stack)+'</td><td>'+(l.block_type?FA.a('block',l.block_type==='attention'&&l.attention_scope==='sliding'?'sliding attention':l.block_type,l.block_type):'—')+'</td><td>'+Z.labHtml(l.attention_scope)+'</td><td>'+(l.ffn_type?FA.a('ffn',l.ffn_type):'—')+'</td><td class="num">'+l.n+'</td><td class="num">'+(l.experts!=null?FA.a('experts',l.experts):'—')+'</td><td class="num">'+(l.topk!=null?FA.a('topk',l.topk):'—')+'</td><td class="num">'+(l.win!=null?FA.a('window',l.win,String(l.win)):'—')+'</td></tr>'}),'No layer layout recorded.');
  h+='<h3 class="h3">Where the parameters live</h3>'+tbl(['Component','Params','Dtype','Size','Used per token'],m.brk.map(function(b){return '<tr><td>'+FA.a('comp',b.component,FA.compLabel(b.component))+'</td><td class="num">'+Z.bigHtml(b.params_logical)+'</td><td>'+dash(b.dtype)+'</td><td class="num">'+(b.bytes!=null?'<span title="'+Z.group(b.bytes)+' bytes">'+Z.fmt.bytes(b.bytes)+'</span>':Z.na())+'</td><td>'+Z.labHtml(b.used_per_token)+'</td></tr>'}),'No breakdown.');
  h+='<h3 class="h3">Files <small>'+m.arts.length+'</small></h3>'+tbl(['Format','Dtype','Quantization','Size','Shards','Tensors','Source'],m.arts.map(function(a){return '<tr><td>'+FA.a('wfmt',a.format,a.format)+'</td><td>'+(a.dtype?FA.a('prec',a.dtype):'—')+'</td><td>'+(a.quant_method?FA.a('prec',a.quant_method):'—')+'</td><td class="num">'+(a.total_size_bytes?(a.total_size_bytes/1e9).toFixed(1)+' GB':'—')+'</td><td class="num">'+dash(a.shard_count)+'</td><td class="num">'+a.tensors.toLocaleString('en-US')+'</td><td>'+link(a.url)+'</td></tr>'}),'No weight files recorded: closed model, or the Hugging Face repository has not been scanned.');
  return h;
}
function tabPrice(m){
  var h='<h3 class="h3">API offerings <small>'+m.api.length+' providers · USD per million tokens</small></h3>';
  h+=tbl(['Provider','Api id','Context','Max out','Quant','Input','Cached in','Output','As of'],m.api.map(function(o){var p={};o.prices.forEach(function(x){if(x.time_window==='any'||!p[x.token_kind])p[x.token_kind]=x.usd_per_mtok});return '<tr><td>'+esc(o.provider)+(o.is_first_party?' <span class="pill p-open">first party</span>':'')+'</td><td class="mono">'+esc(o.api_model_id)+'</td><td class="num">'+num(o.context_length)+'</td><td class="num">'+num(o.max_output_tokens)+'</td><td>'+dash(o.quantization)+'</td><td class="num">'+dash(p.input)+'</td><td class="num">'+dash(p.cached_input)+'</td><td class="num">'+dash(p.output)+'</td><td class="mono">'+dash(o.as_of)+'</td></tr>'}),'No API offerings recorded: no provider price list for this model has been collected (open-weight models are often only self-hosted).');
  h+='<h3 class="h3">Measured at providers <small>OpenRouter snapshot '+(m.orep[0]?esc(m.orep[0].taken_at.slice(0,10)):'')+'</small></h3>'+tbl(['Provider','Tag','Quant','Context','In','Out','Uptime 1d','Latency (30m)','Throughput (30m)'],m.orep.map(function(o){return '<tr><td>'+esc(o.provider)+'</td><td>'+dash(o.tag)+'</td><td>'+dash(o.quantization)+'</td><td class="num">'+num(o.context_length)+'</td><td class="num">'+dash(o.price_in)+'</td><td class="num">'+dash(o.price_out)+'</td><td class="num">'+(o.uptime_1d!=null?o.uptime_1d.toFixed(1)+'%':'—')+'</td><td class="num">'+(o.latency_30m!=null?Math.round(o.latency_30m)+' ms':'—')+'</td><td class="num">'+(o.throughput_30m!=null?o.throughput_30m.toFixed(0)+' tok/s':'—')+'</td></tr>'}),'No measured provider data: this model is not in the OpenRouter snapshot, so there is no uptime, latency or throughput to show.');
  return h;
}
function tabComp(m){
  var h='<h3 class="h3">Training compute <small>'+m.comp.length+'</small></h3>'+tbl(['Scope','Basis','Method','Tokens','FLOP','GPUs','GPU-hours','Days','MFU','Cost USD','Note'],m.comp.map(function(c){return '<tr><td>'+esc(c.scope)+'</td><td>'+pill(c.basis==='reported'?'open':'partial').replace(/open|partial/,c.basis).replace('<span ','<span title="'+esc(BASIS_TIP[c.basis]||'')+'" ')+'</td><td class="mono">'+dash(c.method)+'</td><td class="num">'+num(c.training_tokens)+'</td><td class="num">'+(c.compute_flop?Z.sci(c.compute_flop,1):'—')+'</td><td class="num">'+dash(c.hardware_count)+'</td><td class="num">'+(c.gpu_hours?num(c.gpu_hours):'—')+'</td><td class="num">'+dash(c.wallclock_days)+'</td><td class="num">'+dash(c.mfu)+'</td><td class="num">'+(c.cost_usd?'$'+num(c.cost_usd):'—')+'</td><td class="ev">'+(c.notes?Z.sciIn(c.notes):Z.na())+'</td></tr>'}),'No training-compute figure recorded: neither reported by the vendor nor estimable from published tokens and parameters.')+'<p style="color:var(--mute);font-size:12px">Estimated figures are model-based, not measured.</p>';
  h+='<h3 class="h3">Roofline metrics <small>'+m.der.length+' theoretical upper bounds, per hardware scenario</small></h3>'+tbl(['Metric','Scenario','Value','Unit','Method'],m.der.map(function(d){return '<tr><td><span title="'+esc(d.metric)+'">'+esc(Z.lab(d.metric))+'</span></td><td style="color:var(--mute);overflow-wrap:anywhere" title="'+esc(d.scenario)+'">'+esc(scenario(d.scenario))+'</td><td class="num">'+(d.value!=null?(Math.abs(d.value)>=1000?num(d.value):d.value.toPrecision(4)):'—')+'</td><td>'+dash(d.unit)+'</td><td>'+dash(d.method)+'</td></tr>'}),'No roofline metrics: they need a known parameter count and KV-cache size. Use the GPU fit page for a chosen GPU.');
  return h;
}
function tabOpen(m){
  var h='<div class="tw"><table><thead><tr><th>Component</th><th>Status</th><th>License</th><th>Evidence</th></tr></thead><tbody>';
  CAT.components.forEach(function(c,i){
    var it=m.items[c.name];
    if(i===reqComps().length)h+='<tr><td colspan="4" style="background:var(--soft);font-size:11px;letter-spacing:.05em;text-transform:uppercase;color:var(--mute)">Bonus (do not affect the verdict)</td></tr>';
    h+='<tr><td title="'+esc(c.description)+'"><b>'+esc(c.name.replace(/_/g,' '))+'</b>'+(c.gate?'<div class="mono" style="color:var(--mute)">OSI license required</div>':'')+'</td><td>'+(it?pill(it.s):pill('unknown'))+'</td><td class="mono">'+(it&&it.l?FA.a('lic',it.l)+(it.osi===0?' <span style="color:var(--closed)">not OSI</span>':''):'—')+'</td><td class="ev">'+(it?esc(it.e||'')+(it.n?'<div class="mono" style="margin-top:3px">'+esc(it.n)+'</div>':'')+(it.u?'<div>'+link(it.u)+'</div>':''):'Not recorded')+'</td></tr>'});
  return h+'</tbody></table></div>';
}
function tabTrain(m){
  if(!m.stages.length)return '<div class="empty">No training stages recorded for this model. '+(m.access==='api_only'?'It is API-only and the vendor does not publish its training recipe.':'Its card or paper does not state the stages, or they have not been extracted yet.')+'</div>';
  var h='<div class="tw"><table><thead><tr><th>#</th><th>Stage</th><th>Tokens</th><th>Seq len</th><th>Batch (tok)</th><th>Steps</th><th>Optimizer</th><th>LR peak → min</th><th>Schedule</th><th>Framework</th><th>Hardware</th></tr></thead><tbody>';
  m.stages.forEach(function(s){h+='<tr><td class="num">'+s.stage_order+'</td><td><b>'+esc(s.name)+'</b>'+(s.objective?'<div style="color:var(--mute);font-size:12px">'+esc(s.objective)+'</div>':'')+'</td><td class="num">'+num(s.tokens)+'</td><td class="num">'+num(s.seq_len)+'</td><td class="num">'+num(s.global_batch_tokens)+'</td><td class="num">'+num(s.steps)+'</td><td>'+dash(s.optimizer)+'</td><td class="num">'+(s.lr_peak!=null?Z.val(s.lr_peak).html+(s.lr_min!=null?' → '+Z.val(s.lr_min).html:''):Z.na())+'</td><td>'+dash(s.lr_schedule)+'</td><td>'+dash(s.framework)+'</td><td>'+dash(s.hw)+'</td></tr>'});
  return h+'</tbody></table></div><p style="color:var(--mute);font-size:12px">A dash means the source does not publish the value. Nothing is estimated.</p>';
}
function tabData(m){
  if(!m.ds.length)return '<div class="empty">No datasets linked to this model. '+(m.access==='api_only'?'API-only: the vendor does not name its training data.':'The model card or paper names no training data, or the links have not been added yet.')+'</div>';
  var G={};m.ds.forEach(function(d){(G[d.role]=G[d.role]||[]).push(d)});
  var order=['pretrain','midtrain','sft','preference','rl','referenced','eval'],h='';
  Object.keys(G).sort(function(a,b){return order.indexOf(a)-order.indexOf(b)}).forEach(function(r){
    h+='<h3 class="h3">'+esc(Z.title(r))+' <small>'+G[r].length+' datasets</small></h3><div class="tw"><table><thead><tr><th>Dataset</th><th>License</th><th>Size</th><th>Tokens used</th><th>Weight</th><th>Epochs</th><th>Contents</th></tr></thead><tbody>';
    G[r].forEach(function(d){var x=DS[d.dataset_id]||{};h+='<tr><td><button class="dsbtn" data-ds="'+d.dataset_id+'">'+esc(x.name||'?')+'</button> <small>'+FA.a('dataset',d.dataset_id,(((x.users||[]).length)||'')+' models',{raw:d.dataset_id+(r==='eval'||r==='referenced'?':'+r:''),title:'Show models that use this dataset ('+r+')'})+'</small>'+(x.hf_id?'<div class="mono" style="color:var(--mute)">'+esc(x.hf_id)+'</div>':'')+'</td><td class="mono">'+dash(x.lic||x.license_raw)+'</td><td class="num">'+(x.size_tokens?num(x.size_tokens)+' tok':x.size_samples?num(x.size_samples)+' rows':'—')+'</td><td class="num">'+num(d.tokens)+'</td><td class="num">'+dash(d.weight)+'</td><td class="num">'+dash(d.epochs)+'</td><td>'+((x.comps||[]).length?(x.comps.length+' sources'):'—')+'</td></tr>'});
    h+='</tbody></table></div>'});
  return h+'<p style="color:var(--mute);font-size:12px">Click a dataset to see what is inside it and how it was built.</p>';
}
function pipeHtml(x){
  return '<div class="pipe">'+x.pipe.map(function(p,i){var cnt=[];if(p.docs_in!=null||p.docs_out!=null)cnt.push('docs '+num(p.docs_in)+' → '+num(p.docs_out));if(p.tokens_in!=null||p.tokens_out!=null)cnt.push('tokens '+num(p.tokens_in)+' → '+num(p.tokens_out));
    return '<div class="step"><div class="dot"><b>'+p.o+'</b>'+(i<x.pipe.length-1?'<i></i>':'')+'</div><div class="body"><b>'+esc(p.t.replace(/_/g,' '))+'</b>'+(p.tool?' <span class="mono">'+esc(p.tool)+'</span>':'')+(cnt.length?'<div class="mono" style="color:var(--mute)">'+cnt.join(' · ')+'</div>':'')+(p.params?'<div class="mono" style="color:var(--mute);overflow-wrap:anywhere">'+esc(p.params)+'</div>':'')+(p.notes?'<div style="color:var(--mute)">'+esc(p.notes)+'</div>':'')+(p.url?'<div>'+link(p.url)+'</div>':'')+'</div></div>'}).join('')+'</div>';
}
function tabPipe(m){
  var any=m.ds.filter(function(d){var x=DS[d.dataset_id];return x&&x.pipe.length});
  var h='';
  if(!any.length)h+='<div class="empty">No data-pipeline steps recorded for the datasets of this model.</div>';
  any.forEach(function(d){var x=DS[d.dataset_id];h+='<h3 class="h3"><button class="dsbtn" data-ds="'+x.id+'">'+esc(x.name)+'</button> <small>'+esc(d.role)+' · '+x.pipe.length+' steps</small></h3>'+pipeHtml(x)});
  var no=m.ds.length-any.length;
  if(any.length&&no>0)h+='<p style="color:var(--mute);font-size:12px">'+no+' other linked datasets have no pipeline recorded yet.</p>';
  return h;
}
function tabBench(m){
  if(!m.evals.length)return '<div class="empty">No benchmark results collected for this model yet.</div>';
  var h='';
  var D=(DIV&&DIV.items||[]).filter(function(d){return d.mid===m.id&&d.cause!=='identical_copy'});
  if(D.length)h+='<h3 class="h3">Where sources disagree <small>'+D.length+' benchmarks published by 2+ sources</small></h3><div class="tw"><table><thead><tr><th>Benchmark</th><th>Lowest</th><th>Highest</th><th>Spread (pts)</th><th>Vendor − independent (pts)</th><th>Likely cause</th></tr></thead><tbody>'+D.map(divRow).join('')+'</tbody></table></div>';
  var G={};m.evals.forEach(function(e){(G[e.cat||'other']=G[e.cat||'other']||[]).push(e)});
  h+='<p style="color:var(--mute);font-size:12px">Results are only comparable when effort, harness and shots match. Tier A: independent run with logs. B: independent leaderboard. C: self-reported. "copy" = an aggregator repeating a number another source published.</p>';
  Object.keys(G).sort().forEach(function(c){h+='<h3 class="h3">'+esc(Z.title(c))+' <small>'+G[c].length+'</small></h3><div class="tw"><table><thead><tr><th>Benchmark</th><th>Subset</th><th>Metric</th><th>Score</th><th>Effort</th><th>Shots</th><th>Harness</th><th>Source</th><th>Tier</th></tr></thead><tbody>'+G[c].map(function(e){return '<tr><td>'+(e.url?link(e.url,e.bench):esc(e.bench))+'</td><td>'+dash(e.subset)+'</td><td class="mono">'+dash(e.metric)+'</td><td class="num">'+(e.v!=null?e.v.toFixed(1):e.raw!=null?'<span title="rating, not a percentage">'+(+e.raw).toFixed(0)+'</span>':'—')+'</td><td>'+dash(e.eff)+'</td><td class="num">'+dash(e.shot)+'</td><td>'+dash(e.harness)+'</td><td>'+dash(e.src)+(e.mir?' <span style="color:var(--mute)">copy</span>':'')+(e.kind==='self_reported'?' <span style="color:var(--mute)">vendor</span>':'')+'</td><td>'+dash(e.tier)+'</td></tr>'}).join('')+'</tbody></table></div>'});
  return h;
}
function tabCode(m){
  var h='<h3 class="h3">Code repositories <small>'+m.code.length+'</small></h3>';
  h+=m.code.length?'<div class="tw"><table><thead><tr><th>Repo</th><th>Kind</th><th>License</th><th>Last commit</th></tr></thead><tbody>'+m.code.map(function(r){return '<tr><td>'+link(r.url,r.name||r.url)+'</td><td>'+dash(r.kind)+'</td><td class="mono">'+dash(r.lic)+'</td><td class="mono">'+dash(r.last_commit)+'</td></tr>'}).join('')+'</tbody></table></div>':'<div class="empty">No code repositories recorded.</div>';
  h+='<h3 class="h3">Papers <small>'+m.papers.length+'</small></h3>'+(m.papers.length?'<ul>'+m.papers.map(function(p){return '<li>'+link(p.url,p.title)+'</li>'}).join('')+'</ul>':'<div class="empty">No papers linked.</div>');
  h+='<h3 class="h3">Checkpoints <small>'+m.ckpt.length+'</small></h3>'+(m.ckpt.length?'<ul>'+m.ckpt.map(function(c){return '<li>'+link(c.url)+(c.how?' <span style="color:var(--mute)">'+esc(c.how)+'</span>':'')+'</li>'}).join('')+'</ul>':'<div class="empty">No intermediate checkpoints recorded.</div>');
  return h;
}
})();
