/* recipe.js: pretraining recipe compare. Route: #/recipe?models=<slug>,<slug>[,..]   (default smollm3-3b,olmo-3-1025-7b)
   Data: GET /api/recipe?models= (py/recipe_api.py: stages, per-stage mix components, dedup/filter steps, schedule), the catalogue (architecture, tokenizer vocab),
   GET /api/ideas (evidence chips). Stage -> mix links: seeds/recipe_mixes.csv. Every value links to its dataset, model, feature or idea page; a missing value says "unknown". */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,FA=Z.facet,nf=function(x){return x==null?'':Number(x).toLocaleString('en-US')};
var DEF='smollm3-3b,olmo-3-1025-7b',DOC='https://github.com/sloppylab/mop/blob/main/RECIPE_V0.md';
var DCOL={web:'var(--c1)',code:'var(--c2)',math:'var(--c3)',science:'var(--c5)',reference:'var(--c6)',reasoning:'var(--c8)',synthetic:'var(--c7)',other:'var(--na)'};
var DORDER=['web','code','math','science','reference','reasoning','synthetic','other'];
var UNK='<span style="color:var(--na);font-style:italic">unknown</span>';
var OPEN=/^(odc-by|apache|mit|cc-by|cc0|bsd|odbl|pddl|cdla)/i;
var IDEAS=null;
function ideas(){return IDEAS||(IDEAS=fetch('api/ideas?n=1000').then(function(r){return r.ok?r.json():{ideas:[]}}).then(function(j){return j.ideas||[]}).catch(function(){return []}))}
/* choice -> idea: best-scoring idea whose name matches */
function idea(L,rx){var b=null;L.forEach(function(o){if(rx.test(o.name)&&(!b||o.score>b.score))b=o});return b}
function ichip(L,rx){var o=idea(L,rx);return o?' <a class="vchip" href="'+esc(Z.link('idea',o.slug))+'" title="idea: '+esc(o.name)+' ('+o.np+' papers, '+o.cp+' with claims, '+o.meas+' measured)">idea '+o.np+'p/'+o.meas+'m</a>':''}
function dl(id,t){return id?'<a href="'+esc(Z.link('dataset',id))+'">'+esc(t)+'</a>':esc(t)}
function pct(x){return x==null?'':(x>=10?x.toFixed(1):x>=1?x.toFixed(1):x.toFixed(2))+'%'}
function tok(x){return x==null?UNK:Z.fmt.params(x)}
function lic(c,mixLic){var l=c.lic||c.license_raw;return l?{t:l,mix:false}:mixLic?{t:mixLic,mix:true}:null}
function licChip(l){if(!l)return UNK;var ok=OPEN.test(l.t);return '<span class="vchip" style="'+(ok?'':'background:var(--closed-bg);color:var(--closed)')+'" title="'+(l.mix?'licence of the mix card (the component row has none)':'licence of the component dataset')+'">'+esc(l.t)+(l.mix?' (mix)':'')+'</span>'}
function dom(d){return '<i style="display:inline-block;width:9px;height:9px;border-radius:2px;background:'+DCOL[d]+'"></i>'}

function bar(parts,total,h){  /* parts [{w,col,href,title,hatch}] */
  return '<div role="img" style="display:flex;height:'+(h||16)+'px;border-radius:5px;overflow:hidden;gap:1px;background:var(--soft)">'+parts.filter(function(p){return p.w>0}).map(function(p){
    var st='width:'+(100*p.w/total).toFixed(3)+'%;background:'+(p.hatch?'repeating-linear-gradient(45deg,var(--na-bg),var(--na-bg) 4px,var(--line) 4px,var(--line) 6px)':p.col);
    return p.href?'<a href="'+esc(p.href)+'" title="'+esc(p.title)+'" style="'+st+'"></a>':'<span title="'+esc(p.title)+'" style="'+st+'"></span>'}).join('')+'</div>'}
function legend(doms){return '<div style="display:flex;gap:10px;flex-wrap:wrap;font-size:11px;color:var(--mute);margin-top:3px">'+doms.map(function(d){return '<span>'+dom(d[0])+' '+d[0]+' <b style="color:var(--ink)">'+pct(d[1])+'</b></span>'}).join('')+'</div>'}

/* ---- per-model derived numbers */
function comps(s){return s.mix?s.mix.components:[]}
function known(s){return comps(s).length>0&&s.mix.components.some(function(c){return c.share_pct!=null})}
function stageDoms(s){var o={};comps(s).forEach(function(c){if(c.share_pct!=null)o[c.dom]=(o[c.dom]||0)+c.share_pct});return o}
function aggregate(M){  /* token-weighted domain share over all stages; unknown = tokens of stages without a recorded mix */
  var o={},unk=0,tot=0,top={};
  M.stages.forEach(function(s){var t=s.tokens||0;tot+=t;
    if(!known(s)){unk+=t;return}
    var sm=comps(s).reduce(function(a,c){return a+(c.share_pct||0)},0)||100;
    comps(s).forEach(function(c){if(c.share_pct==null)return;var w=t*c.share_pct/sm;o[c.dom]=(o[c.dom]||0)+w;var k=c.dom,cur=top[k];if(!cur||w>cur.w)top[k]={w:w,id:c.child_id||s.mix.id,name:c.name}})});
  return {o:o,unk:unk,tot:tot,top:top}}
function aggHtml(M){
  var A=aggregate(M);if(!A.tot)return UNK;
  var parts=DORDER.filter(function(d){return A.o[d]}).map(function(d){return {w:A.o[d],col:DCOL[d],href:Z.link('dataset',A.top[d].id),title:d+' '+pct(100*A.o[d]/A.tot)+' of all stage tokens; largest source: '+A.top[d].name}});
  if(A.unk)parts.push({w:A.unk,hatch:1,title:'no composition recorded for '+pct(100*A.unk/A.tot)+' of tokens'});
  var L=DORDER.filter(function(d){return A.o[d]}).map(function(d){return [d,100*A.o[d]/A.tot]});if(A.unk)L.push(['other',0]),L.pop();
  return bar(parts,A.tot,22)+legend(L)+(A.unk?'<div style="font-size:11px;color:var(--mute);margin-top:2px">hatched: '+pct(100*A.unk/A.tot)+' of tokens have no recorded mix (unknown)</div>':'')}

/* ---- sections */
function overview(M,m){var f=m&&FA.feat(m),mo=M.model,pre=M.stages.filter(function(s){return s.name==='pretrain'||s.name==='anneal'}).reduce(function(a,s){return a+(s.tokens||0)},0);
  return '<div><a href="'+esc(Z.link('model',mo.slug))+'"><b>'+esc(mo.name)+'</b></a></div><div style="color:var(--mute);font-size:12px">'+esc(mo.release_date||'release unknown')+' · '+(mo.params_total?Z.fmt.params(mo.params_total)+' params':'params unknown')+(mo.openness_class?' · <a href="'+esc(Z.link('oss'))+'">'+esc(mo.openness_class.replace(/_/g,' '))+'</a>':'')+'</div>'+
   '<div style="margin-top:4px">pretraining <b>'+(pre?Z.fmt.params(pre):'?')+'</b> tokens'+(mo.params_total&&pre?' <small style="color:var(--mute)">('+Math.round(pre/mo.params_total)+' per param)</small>':'')+' · all stages <b>'+Z.fmt.params(M.tokens_total)+'</b></div>'}
function tokBars(M,mx){return M.stages.map(function(s){
  return '<div style="display:grid;grid-template-columns:110px 1fr 56px;gap:6px;align-items:center;font-size:12px;margin:2px 0"><span style="color:var(--mute)">'+s.order+' '+esc(s.name.replace('_',' '))+'</span><span style="background:var(--soft);border-radius:3px;height:12px;display:block"><span style="display:block;height:12px;border-radius:3px;background:var(--c1);width:'+Math.max(.6,100*(s.tokens||0)/mx).toFixed(2)+'%"></span></span><b style="text-align:right">'+tok(s.tokens)+'</b></div>'}).join('')}
function sourceRows(s){
  var sm=s.mix.components.length;return '<details style="margin-top:4px"><summary style="cursor:pointer;font-size:12px;color:var(--mute)">all '+sm+' sources: licence, data dates, ablation evals</summary><table style="width:100%;font-size:12px;margin-top:4px"><thead><tr><th>source</th><th>share</th><th>licence</th><th>data dates</th><th>evals</th></tr></thead><tbody>'+
   s.mix.components.map(function(c){var l=lic(c,s.mix.lic),dt=c.data_from||c.data_to?esc((c.data_from||'?')+' → '+(c.data_to||'?')):UNK;
     return '<tr><td>'+dom(c.dom)+' '+(c.child_id?dl(c.child_id,c.name):esc(c.name))+'</td><td style="text-align:right">'+(c.share_pct!=null?pct(c.share_pct):UNK)+'</td><td>'+licChip(l)+'</td><td>'+dt+'</td><td>'+(c.evals?'<a href="'+esc(Z.link('dataset',c.child_id))+'" title="rows in dataset_quality_evals, papers">'+c.evals+' ('+c.eval_papers+'p)</a>':'<span style="color:var(--na)">0</span>')+'</td></tr>'}).join('')+'</tbody></table></details>'}
function stageCard(s){
  var h='<div style="border:1px solid var(--line);border-radius:8px;padding:7px 9px;margin:6px 0;background:var(--panel)"><div style="display:flex;justify-content:space-between;gap:6px;font-size:13px"><b>'+s.order+'. '+esc(s.name.replace('_',' '))+'</b><span>'+tok(s.tokens)+' tokens'+(s.seq_len?' · seq '+nf(s.seq_len):'')+'</span></div>';
  if(!s.mix)return h+'<div style="font-size:12px">mix: '+UNK+' <small style="color:var(--mute)">(no dataset linked to this stage)</small></div></div>';
  var mx=s.mix;h+='<div style="font-size:12px;margin:2px 0">'+dl(mx.id,mx.name)+' · '+licChip(lic({lic:mx.lic,license_raw:mx.license_raw}))+' · '+(mx.data_from||mx.data_to?esc((mx.data_from||'?')+' → '+(mx.data_to||'?')):'dates '+UNK)+'</div>';
  if(!known(s))return h+'<div style="font-size:12px">composition: '+UNK+' <small style="color:var(--mute)">('+mx.components.length+' component rows, none with a share)</small></div>'+(mx.components.length?sourceRows(s):'')+'</div>';
  var sm=mx.components.reduce(function(a,c){return a+(c.share_pct||0)},0);
  h+=bar(mx.components.filter(function(c){return c.share_pct!=null}).map(function(c){return {w:c.share_pct,col:DCOL[c.dom],href:Z.link('dataset',c.child_id||mx.id),title:c.name+' '+pct(c.share_pct)+' ('+c.dom+')'}}),Math.max(sm,100),18);
  var D=stageDoms(s);h+=legend(DORDER.filter(function(d){return D[d]}).map(function(d){return [d,D[d]]}));
  if(Math.abs(sm-100)>2)h+='<div style="font-size:11px;color:var(--c3)">shares sum to '+sm.toFixed(1)+'% (as recorded)</div>';
  h+='<div style="font-size:12px;margin-top:3px">'+mx.components.filter(function(c){return c.share_pct!=null}).slice(0,4).map(function(c){return dom(c.dom)+' '+(c.child_id?dl(c.child_id,c.name):esc(c.name))+' <b>'+pct(c.share_pct)+'</b>'}).join(' · ')+'</div>';
  return h+sourceRows(s)+'</div>'}
function licRow(M){var o={},unk=0,tot=0;
  M.stages.forEach(function(s){var t=s.tokens||0;tot+=t;if(!known(s)){unk+=t;return}var sm=comps(s).reduce(function(a,c){return a+(c.share_pct||0)},0)||100;
    comps(s).forEach(function(c){if(c.share_pct==null)return;var l=lic(c,s.mix.lic);var k=l?l.t+(l.mix?' (mix)':''):'unknown';o[k]=(o[k]||0)+t*c.share_pct/sm})});
  var K=Object.keys(o).sort(function(a,b){return o[b]-o[a]});
  return K.map(function(k){return '<div style="font-size:12px;margin:2px 0">'+(k==='unknown'?UNK:licChip({t:k.replace(' (mix)',''),mix:/\(mix\)$/.test(k)}))+' <b>'+pct(100*o[k]/tot)+'</b> of tokens</div>'}).join('')+(unk?'<div style="font-size:12px;margin:2px 0">'+UNK+' <b>'+pct(100*unk/tot)+'</b> (stages without a recorded mix)</div>':'')}
function datesRow(M){var lo=null,hi=null,n=0,k=0;
  M.stages.forEach(function(s){comps(s).forEach(function(c){n++;if(c.data_from||c.data_to)k++;if(c.data_from&&(!lo||c.data_from<lo))lo=c.data_from;if(c.data_to&&(!hi||c.data_to>hi))hi=c.data_to});if(s.mix&&!comps(s).length){n++;if(s.mix.data_from||s.mix.data_to)k++;if(s.mix.data_from&&(!lo||s.mix.data_from<lo))lo=s.mix.data_from;if(s.mix.data_to&&(!hi||s.mix.data_to>hi))hi=s.mix.data_to}});
  return (lo||hi?'<b>'+esc(lo||'?')+' → '+esc(hi||'?')+'</b>':UNK)+'<div style="font-size:12px;color:var(--mute)">dates known for '+k+' of '+n+' sources; the span is over those only</div>'}
var STEPRX={dedup_exact:/dedup/i,dedup_fuzzy:/minhash|dedup/i,heuristic_filter:/heuristic/i,classifier_filter:/educational.*filter|quality/i,decontaminate:/decontamination/i,language_id:/language-identification/i,synthetic_gen:/synthetic-(data|annotation)/i};
function stepsRow(M,L){
  if(!M.steps.length)return UNK+' <small style="color:var(--mute)">(no pipeline_steps for these datasets)</small>';
  var g={};M.steps.forEach(function(x){(g[x.step_type]=g[x.step_type]||[]).push(x)});
  return Object.keys(g).map(function(k){var a=g[k];return '<details style="margin:3px 0"><summary style="cursor:pointer"><b>'+esc(k.replace(/_/g,' '))+'</b> ×'+a.length+(STEPRX[k]?ichip(L,STEPRX[k]):'')+'</summary><ul style="margin:3px 0 3px 16px;padding:0;font-size:12px">'+a.slice(0,14).map(function(x){return '<li>'+dl(x.dataset_id,x.dname)+': '+esc(x.tool||'tool unknown')+(x.notes?' <span style="color:var(--mute)">'+esc(x.notes.replace(/\s*\((card|paper)[^)]*$/,''))+'</span>':'')+(x.url?' '+Z.ext(x.url,'src'):'')+'</li>'}).join('')+(a.length>14?'<li>… '+(a.length-14)+' more</li>':'')+'</ul></details>'}).join('')}
function lr(x){return x==null?UNK:x===0?'0':x>=0.001?String(+x.toPrecision(2)):Number(x).toExponential(1).replace('e-','e-')}
function schedRow(M,L){
  var any=M.stages.some(function(s){return s.lr_peak!=null||s.lr_schedule});
  return M.stages.map(function(s){return '<div style="font-size:12px;margin:2px 0"><span style="color:var(--mute)">'+s.order+' '+esc(s.name.replace('_',' '))+'</span> peak '+lr(s.lr_peak)+' → min '+lr(s.lr_min)+' · '+(s.lr_schedule?esc(s.lr_schedule)+(/wsd|warmup/i.test(s.lr_schedule)?ichip(L,/warmup.?stable|wsd/i):ichip(L,/^cosine-learning-rate-schedule$/)):UNK)+' · warmup '+(s.warmup!=null?nf(s.warmup):'unknown')+' · batch '+(s.batch?Z.fmt.params(s.batch)+' tok':'unknown')+'</div>'}).join('')+(any?'':'')}
function archRow(m,k,vals,L){
  var f=m&&FA.feat(m);if(!f)return UNK;var v=typeof vals==='function'?vals(f,m):vals;if(v==null||(Array.isArray(v)&&!v.length))return UNK;
  return (Array.isArray(v)?v:[v]).map(function(x){return FA.a(k,x)}).join(', ')}
var ARCH=[['Attention','attn',function(f){return f.attn},/grouped-query|latent-attention/i],['KV heads / heads','kvheads',function(f){return f.kvheads},null,function(f){return f.heads}],['Normalisation','norm',function(f){return f.norm},/rmsnorm|layer.?norm/i],['Activation','act',function(f){return f.act},/swiglu|silu/i],
  ['Position encoding','pos',function(f){return f.pos},/rope|nope|yarn/i],['QK-norm','qknorm',function(f){return f.qknorm},/qk.?norm/i],['MoE','moe',function(f){return f.moe},/mixture-of-experts/i],['Tied embeddings','tie',function(f){return f.tie},null],['Layers','layers',function(f){return f.layers},null],['Vocabulary','vocab',function(f){return f.vocab},null]];

function table(rows,cols){
  return '<section class="panel" style="margin-top:10px;padding:8px 10px;overflow-x:auto"><table style="width:100%;table-layout:fixed;border-collapse:collapse;min-width:'+(150+cols*300)+'px"><colgroup><col style="width:150px">'+Array(cols+1).join('<col>')+'</colgroup><tbody>'+rows.map(function(r){
    return '<tr style="border-top:1px solid var(--line)"><th style="text-align:left;vertical-align:top;padding:8px 6px;background:none;white-space:normal;text-transform:none;font-size:12px;letter-spacing:0;color:var(--mute)">'+r[0]+'</th>'+r[1].map(function(c){return '<td style="vertical-align:top;padding:8px 6px">'+c+'</td>'}).join('')+'</tr>'}).join('')+'</tbody></table></section>'}

function render(el,arg,P){
  var slugs=((P&&P.models)||DEF).split(',').filter(Boolean).slice(0,4);
  el.innerHTML='<section class="panel detail"><div class="empty">Loading recipes…</div></section>';
  return Promise.all([fetch('api/recipe?models='+encodeURIComponent(slugs.join(','))).then(function(r){return r.json().then(function(j){if(!r.ok)throw new Error(j.error||'HTTP '+r.status);return j})}),ideas(),Z.data.catalog()]).then(function(a){
    var R=a[0],L=a[1],cat=a[2],Ms=R.models.filter(function(x){return !x.error}),cols=Ms.length,cm=Ms.map(function(M){return cat.models.filter(function(m){return m.slug===M.model.slug})[0]});
    var have={};Ms.forEach(function(M){have[M.model.slug]=1});
    var add=R.candidates.filter(function(c){return !have[c.slug]});
    var url=function(s){return Z.link('recipe','',{models:s.join(',')})};
    var h='<div class="dh"><div><h2>Recipe compare <small style="font-weight:400;color:var(--mute)">pretraining data, schedule and architecture side by side</small></h2>'+
     '<div class="sub"><span>Stage mixes: <code>seeds/recipe_mixes.csv</code> + <code>dataset_components</code>; steps: <code>pipeline_steps</code>; every value links to its page, gaps say unknown.</span> <span>Plan: <a href="'+esc(DOC)+'" target="_blank" rel="noopener">mop/RECIPE_V0.md</a> (v0 recipe, candidate pool, proxy experiments)</span></div></div></div>'+
     '<div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin:8px 0">'+Ms.map(function(M){return '<span class="vchip"><a href="'+esc(Z.link('model',M.model.slug))+'">'+esc(M.model.name)+'</a> '+(Ms.length>1?'<a href="'+esc(url(slugs.filter(function(x){return x!==M.model.slug})))+'" title="remove" aria-label="remove '+esc(M.model.name)+'">&times;</a>':'')+'</span>'}).join('')+
     (slugs.length<4&&add.length?'<span style="color:var(--mute);font-size:12px">add:</span>'+add.map(function(c){return '<a class="chip" href="'+esc(url(slugs.concat([c.slug])))+'">+ '+esc(c.name)+'</a>'}).join(''):'')+'</div>';
    var mxt=Math.max.apply(null,Ms.map(function(M){return Math.max.apply(null,M.stages.map(function(s){return s.tokens||0}))}));
    var rows=[['Model',Ms.map(function(M,i){return overview(M,cm[i])})],
      ['Tokens per stage',Ms.map(function(M){return tokBars(M,mxt)})],
      ['Domain mix over all stages <small>(token-weighted; click a colour for its largest source)</small>',Ms.map(aggHtml)],
      ['Data mix per stage <small>(colour = domain; click a segment for the dataset)</small>',Ms.map(function(M){return M.stages.map(stageCard).join('')||UNK})],
      ['Licences <small>(by token share)</small>',Ms.map(licRow)],
      ['Data dates',Ms.map(datesRow)],
      ['Dedup and filter steps <small>(datasets in the mixes; idea chips = papers/measured claims)</small>',Ms.map(function(M){return stepsRow(M,L)})],
      ['Schedule and optimiser',Ms.map(function(M){return schedRow(M,L)})],
      ['Tokenizer',Ms.map(function(M,i){var f=cm[i]&&FA.feat(cm[i]),t=M.tokenizer;return (f&&f.vocab?'vocab '+FA.a('vocab',f.vocab)+'<br>':'')+(t?esc(t.evidence||'')+(t.url?' '+Z.ext(t.url,'source'):''):UNK)})]];
    ARCH.forEach(function(A){rows.push([A[0],Ms.map(function(M,i){var m=cm[i];var v=archRow(m,A[1],A[2]);if(A[4]&&m){var f=FA.feat(m);v=(f.kvheads!=null?FA.a('kvheads',f.kvheads):UNK)+' / '+(f.heads!=null?FA.a('heads',f.heads):UNK)}
      var rx=A[3];if(A[1]==='attn'&&m){var at=(FA.feat(m).attn||[]).join(' ');rx=/GQA/.test(at)?/grouped-query/i:/MLA/.test(at)?/latent-attention/i:null}else if(A[1]==='moe'){rx=/yes/.test(String(m&&FA.feat(m).moe))?A[3]:null}else if(A[1]==='qknorm'){rx=/yes/.test(String(m&&FA.feat(m).qknorm))?A[3]:null}
      return v+(rx?ichip(L,rx):'')}) ])});
    el.innerHTML=h+table(rows,cols)+'<div style="font-size:12px;color:var(--mute);margin:10px 2px">Checks: SmolLM3 reports 11.1T pretraining tokens in 3 stages (8T + 2T + 1.1T); OLMo 3 7B ~5.9T of Dolma 3 Mix. Models whose mixes are unmapped list their attached datasets in <code>/api/recipe</code> (<code>datasets_attached</code>).</div>';
  }).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(e.message)+'</div></section>';console.error(e)})}
Z.view('recipe',{title:'Recipe compare',nav:false,group:'datasets',render:render});
})();
