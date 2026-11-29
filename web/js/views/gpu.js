/* gpu.js: what runs on my GPU, and how fast? Route: #/gpu?hw=<name>&quant=ckpt|bf16|fp8|q4&ctx=<tokens>&n=1|2|4|8&model=<slug>&all=1
   Every number (weights, KV, fit, decode tok/s, FLOPs) comes from /api/fit: the one Rust serving calculation (`zoo report fit`).
   This file only asks and draws. A model with no recorded attention geometry shows "KV ?" and a bound, never a zero. */
(function(){
'use strict';
var Z=window.Z;if(!Z)return;
var esc=Z.esc,num=Z.fmt.params;

var QUANT={ckpt:{bpp:null,name:'as published'},bf16:{bpp:2,name:'bf16 / fp16'},fp8:{bpp:1,name:'fp8'},q4:{bpp:0.5,name:'4-bit'}};
var CTXS=[4096,32768,131072],NGS=[1,2,4,8];
var DEF_HW='RTX 4090';
var SHORT={fully_open:'Fully open',open_science:'Open science',open_weights_permissive:'permissive',open_weights_restricted:'restricted',open_weights_noncommercial:'non-commercial',open_weights_unknown_license:'license ?',proprietary:'proprietary'};
var chart=null;

/* ---------- formatting ---------- */
function by(x){                                    /* bytes -> decimal GB (1e9), as physics.py */
  if(x==null||isNaN(x))return '—';
  if(x>=1e12)return (x/1e12).toFixed(2)+' TB';
  if(x>=1e10)return (x/1e9).toFixed(1)+' GB';
  if(x>=1e9)return (x/1e9).toFixed(2)+' GB';
  if(x>=1e6)return Math.round(x/1e6)+' MB';
  return Math.round(x)+' B';
}
function tk(x){return x>=10?String(Math.round(x)):x>=1?x.toFixed(1):x.toFixed(2)}
function ctxLabel(c){return Math.round(c/1024)+'k'}

/* ---------- serving numbers: one call to /api/fit ---------- */
function fitAll(slugs,C,hwName){
  return Z.data.fit(slugs,{gpu:hwName,gpus:C.n,ctx:C.ctx,batch:1,quant:C.q==='ckpt'?'':C.q});
}
/* one /api/fit answer -> the row the table draws */
function rowOf(m,f,C,cap){
  var known=f.kv_known!==false,need=f.total_gb*1e9,fits=f.fits;
  return {m:m,f:f,w:f.weights_gb*1e9,kv:known?f.kv_gb*1e9:null,need:need,cap:cap,fill:need/cap,
    fit:!fits?'no':known?'yes':'unknown',toks:f.decode_tok_s_total,bound:!known||f.bound!=='memory'};
}

/* ---------- controls ---------- */
function cfg(P,HW){
  var q=QUANT[P.quant]?P.quant:'q4',n=+P.n,ctx=+P.ctx;
  if(NGS.indexOf(n)<0)n=1;
  if(CTXS.indexOf(ctx)<0)ctx=32768;
  var hw=HW.filter(function(h){return h.name===P.hw})[0]||HW.filter(function(h){return h.name===DEF_HW})[0]||HW[0];
  return {q:q,bpp:QUANT[q].bpp,n:n,ctx:ctx,hw:hw,all:P.all==='1'||P.all==='true',model:P.model||''};
}
function hwOptions(HW,cur){
  var G={};HW.forEach(function(h){var v=h.vendor||'other';(G[v]=G[v]||[]).push(h)});
  return Object.keys(G).sort().map(function(v){
    return '<optgroup label="'+esc(v)+'">'+G[v].sort(function(a,b){return a.memory_gb-b.memory_gb||a.name.localeCompare(b.name)}).map(function(h){
      return '<option value="'+esc(h.name)+'"'+(h.name===cur?' selected':'')+' title="'+esc(h.memory_gb+' GB · '+h.mem_bandwidth_tbs+' TB/s · '+(h.source_url||'no source recorded'))+'">'+esc(h.name)+' · '+h.memory_gb+' GB</option>';
    }).join('')+'</optgroup>';
  }).join('');
}
function controls(C,HW,counts){
  var L='display:flex;flex-direction:column;gap:4px;font-size:11px;letter-spacing:.05em;text-transform:uppercase;color:var(--mute)';
  return '<div class="panel" style="padding:10px;display:grid;grid-template-columns:minmax(190px,2.2fr) repeat(3,minmax(86px,1fr)) auto;gap:8px;align-items:end;margin-bottom:12px">'+
    '<label style="'+L+'">GPU<select id="c-hw" aria-label="GPU">'+hwOptions(HW,C.hw.name)+'</select></label>'+
    '<label style="'+L+'">GPUs<select id="c-n" aria-label="GPU count">'+NGS.map(function(n){return '<option value="'+n+'"'+(n===C.n?' selected':'')+'>'+n+'×</option>'}).join('')+'</select></label>'+
    '<label style="'+L+'">Quantization<select id="c-q" aria-label="Quantization">'+Object.keys(QUANT).map(function(k){return '<option value="'+k+'"'+(k===C.q?' selected':'')+'>'+QUANT[k].name+'</option>'}).join('')+'</select></label>'+
    '<label style="'+L+'">Context<select id="c-ctx" aria-label="Context length">'+CTXS.map(function(c){return '<option value="'+c+'"'+(c===C.ctx?' selected':'')+'>'+ctxLabel(c)+'</option>'}).join('')+'</select></label>'+
    '<label style="display:flex;align-items:center;gap:6px;font-size:12px;color:var(--ink);padding-bottom:8px;white-space:nowrap"><input type="checkbox" id="c-all"'+(C.all?' checked':'')+'> show models that don\'t fit <small style="color:var(--mute)">('+counts.no+')</small></label>'+
    '</div>';
}
function wire(el,C){
  var g=function(id,fn){var e=Z.$('#'+id,el);if(e)e.onchange=function(){fn(e)}};
  g('c-hw',function(e){Z.setParams({hw:e.value,model:C.model||''});Z.refresh()});
  g('c-n',function(e){Z.setParams({n:e.value});Z.refresh()});
  g('c-q',function(e){Z.setParams({quant:e.value});Z.refresh()});
  g('c-ctx',function(e){Z.setParams({ctx:e.value});Z.refresh()});
  g('c-all',function(e){Z.setParams({all:e.checked?'1':''});Z.refresh()});
}

/* ---------- table ---------- */
function fitPill(r){
  var T={yes:['p-open','fits','needs '+by(r.need)+' of '+by(r.cap)+' ('+Math.round(r.fill*100)+'%; at most 90% of memory is usable)'],
    no:['p-closed','won\'t fit','needs '+by(r.need)+', usable '+by(r.cap*0.9)+' of '+by(r.cap)],
    unknown:['p-na','KV ?','weights = '+by(r.w)+' fit; no attention geometry recorded, so the KV cache is not counted']};
  var t=T[r.fit];
  return '<span class="pill '+t[0]+'" title="'+esc(t[2])+'">'+esc(t[1])+'</span>';
}
function rowH(r,C){
  var m=r.m,f=r.f,cl=Z.cls(m),pct=Math.max(1.5,Math.min(100,r.need/r.cap*100));
  var col=r.fit==='no'?'var(--closed)':r.fit==='unknown'?'var(--na)':'var(--open)';
  var moe=m.facts&&m.facts.is_moe;
  var act=m.active?num(m.active)+' active':moe?'active ?':'all active';
  var ml=['weights '+by(r.w)+' ('+f.weights_source+')',
    r.kv!=null?'KV cache at '+C.ctx+' tokens, batch 1: '+by(r.kv):'KV cache: not recorded, so not counted (never guessed)',
    'total '+by(r.need)+' of '+by(r.cap)+' ('+Math.round(r.fill*100)+'%)'];
  var sl=['step bound: '+f.bound+' ('+f.tensor_precision+' peak)','≈ '+tk(f.decode_tok_s_total)+' tok/s on '+f.gpus+'× '+C.hw.name,'GFLOP per token: '+(f.gflop_per_token==null?'?':f.gflop_per_token.toFixed(1)),'roofline upper bound; prefill and interconnect are not included'];
  var kmax=m.ctx&&C.ctx>m.ctx?'<sup style="color:var(--na)" title="'+esc('The chosen context ('+C.ctx+') is longer than the model\'s recorded maximum ('+m.ctx+'); its KV size is extrapolated.')+'">*</sup>':'';
  return '<tr data-slug="'+esc(m.slug)+'" style="cursor:pointer'+(C.model===m.slug?';background:var(--soft);box-shadow:inset 3px 0 0 var(--accent)':'')+'">'+
    '<td><a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(m.slug)+'</a>'+(moe?' <span class="pill p-na" title="mixture of experts: only the active experts are read per token">MoE</span>':'')+'</td>'+
    '<td><a class="fl" href="'+esc(Z.facet.href('cls',m.cls))+'" title="'+esc(cl.d+' (click: all models with this openness)')+'"><span class="pill '+cl.c+'">'+esc(SHORT[m.cls]||cl.t)+'</span></a></td>'+
    '<td class="num">'+num(m.ptot)+'<br><small style="color:var(--mute)">'+act+'</small></td>'+
    '<td class="num" title="'+esc(ml.join('\n'))+'"><b>'+by(r.need)+'</b>'+kmax+' <small style="color:var(--mute)">/ '+by(r.cap)+'</small>'+
      '<div class="share" style="margin-top:4px;background:var(--na-bg)" title="'+esc(r.fit==='unknown'?'known bytes only; KV cache unknown':'memory needed of memory available')+'"><i style="width:'+pct.toFixed(1)+'%;background:'+col+'"></i></div>'+
      '<small style="color:var(--mute)">'+(r.fit==='unknown'?'known only · '+Math.round(r.fill*100)+'%':'uses '+Math.round(r.fill*100)+'%')+'</small></td>'+
    '<td class="num" title="'+esc(sl.join('\n'))+'"><b'+(r.bound?' style="color:var(--mute)"':'')+'>'+(r.fit==='unknown'?'≤ ':'')+tk(r.toks)+'</b></td>'+
    '<td>'+fitPill(r)+'</td></tr>';
}
function table(el,rows,C){
  el.innerHTML=(rows.length?'':'<div class="empty">Nothing to list: no sized model fits this GPU, precision and context. Tick "show models that do not fit", add GPUs, or use 4-bit weights.</div>')+'<div class="tw"><table><thead><tr><th>Model</th><th>Openness</th><th class="r" title="parameter count: total, and active per token for mixture-of-experts">Params <small>total / active</small></th><th class="r" title="weights + KV cache at the chosen context, batch 1, against the memory of the chosen GPUs; GB = 1e9 bytes">Memory needed / available (GB)</th><th class="r" title="roofline upper bound on single-stream decode, tokens per second">Est. decode (tok/s)</th><th title="fits = weights and KV cache fit in 90% of GPU memory">Fits</th></tr></thead><tbody>'+
    rows.map(function(r){return rowH(r,C)}).join('')+'</tbody></table></div>';
  el.querySelectorAll('tr[data-slug]').forEach(function(tr){
    tr.onclick=function(e){if(e.target.closest&&e.target.closest('a,button,input'))return;Z.setParams({model:tr.dataset.slug});Z.refresh()};
  });
}

/* ---------- one model against every GPU ---------- */
function breakdown(el,C,HW,m){
  return Promise.all(HW.map(function(h){return Z.data.fit([m.slug],{gpu:h.name,gpus:C.n,ctx:C.ctx,batch:1,quant:C.q==='ckpt'?'':C.q}).then(function(F){return {h:h,f:F.models[0]}})})).then(function(res){
  var cur=res.filter(function(x){return x.h.name===C.hw.name})[0]||res[0],f=cur.f;
  if(f.error){el.insertAdjacentHTML('beforeend','<div class="empty" style="margin-top:12px">'+esc(m.slug)+': '+esc(f.error)+'</div>');return}
  var known=f.kv_known!==false;
  var rows=res.map(function(x){
    var h=x.h,g=x.f,c=C.n*h.memory_gb*1e9,w=g.weights_gb*1e9,kv=known?g.kv_gb*1e9:0,need=g.total_gb*1e9,usable=0.9*c,parts=[];
    parts.push({v:w/1e9,color:'c3',title:'weights ('+QUANT[C.q].name+')'});
    if(known)parts.push({v:kv/1e9,color:'c1',title:'KV cache + recurrent state @ '+ctxLabel(C.ctx)});
    if(need>c)parts.push({v:(need-c)/1e9,color:'neg',title:'over capacity'});
    else parts.push({v:(c-need)/1e9,color:'mid',title:'headroom (the last 10% of memory is reserved)'});
    return {label:C.n+'× '+h.name+' · '+by(c)+(h.name===C.hw.name?' · selected':'')+' · '+(!g.fits?'over by '+by(need-usable):!known?'KV ?':'fits'),
      parts:parts,fit:!g.fits?'no':'yes',need:need,cap:c};
  }).sort(function(a,b){return a.cap-b.cap||a.label.localeCompare(b.label)});
  var fits=rows.filter(function(r){return r.fit==='yes'}).length;
  function card(v,l,t){return '<div title="'+esc(t||'')+'"><small>'+esc(l)+'</small><span class="mono">'+v+'</span></div>'}
  var cap=C.n*C.hw.memory_gb*1e9;
  var h='<h3 class="h3">Breakdown: <a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(m.slug)+'</a> <small>'+QUANT[C.q].name+' · '+ctxLabel(C.ctx)+' context · '+C.n+'× GPU · batch 1</small> <button class="chip" id="clear-model" style="margin-left:auto">clear breakdown</button></h3>';
  h+='<div class="kv">'+
    card(by(f.weights_gb*1e9),'weights',f.weights_source)+
    card(known?by(f.kv_gb*1e9):'KV ?','KV cache @ '+ctxLabel(C.ctx),known?'per-layer attention geometry (GQA, MLA, sliding, compressed) at this context':'No attention geometry recorded: not guessed')+
    card('<b>'+by(f.total_gb*1e9)+'</b>','total needed',known?'Weights + KV + state':'Lower bound: the KV cache is not included')+
    card(by(cap*0.9),'usable on '+C.n+'× '+C.hw.name,'90% of '+by(cap)+'; the rest is the runtime reserve')+
    card(f.min_gpus==null?'>64':f.min_gpus+'×','min GPUs',f.min_gpus==null?'does not fit on 64 GPUs':'smallest count whose usable memory holds it')+
    card(tk(f.decode_tok_s_total)+' tok/s','decode, '+f.gpus+'× GPU',f.bound+'-bound roofline')+'</div>';
  h+='<p style="color:var(--mute);font-size:12px;margin:6px 0">At this precision and context it fits on <b>'+fits+' of '+HW.length+'</b> GPUs. Bars end at the GPU\'s memory when it fits; the red tail is the deficit. A "KV ?" row is a lower bound.</p><div id="gpubars"></div>';
  el.insertAdjacentHTML('beforeend','<section class="panel detail" style="margin-top:12px">'+h+'</section>');
  var cl=Z.$('#clear-model',el);if(cl)cl.onclick=function(){Z.setParams({model:''});Z.refresh()};
  if(chart&&chart.destroy)chart.destroy();
  chart=Z.chart.bars(Z.$('#gpubars',el),{
    rows:rows,stacked:true,xLabel:'GB (1e9 bytes)',
    legend:[{label:'weights',color:'c3'},{label:'KV cache',color:'c1'},{label:'headroom',color:'mid'},{label:'over capacity',color:'neg'}]
  });
  });
}

/* ---------- view ---------- */
function draw(el,CAT,HW,P,F){
  var C=cfg(P,HW);
  if(!C.hw){el.innerHTML='<div class="empty">The registry has no GPU specs (the <span class="mono">hardware</span> table is empty).</div>';return}
  if(chart&&chart.destroy){chart.destroy();chart=null}
  var cap=C.n*C.hw.memory_gb*1e9;
  var sized=CAT.models.filter(function(m){return m.ptot&&m.ptot>=1e6});
  var broken=CAT.models.filter(function(m){return m.ptot&&m.ptot<1e6});
  var fb={};(F.models||[]).forEach(function(f){fb[f.slug]=f});
  var errs=sized.filter(function(m){return !fb[m.slug]||fb[m.slug].error});
  var rows=sized.filter(function(m){return fb[m.slug]&&!fb[m.slug].error}).map(function(m){return rowOf(m,fb[m.slug],C,cap)});
  rows.sort(function(a,b){return b.m.ptot-a.m.ptot||a.m.slug.localeCompare(b.m.slug)});
  var fit=rows.filter(function(r){return r.fit==='yes'||r.fit==='unknown'});
  var unk=rows.filter(function(r){return r.fit==='unknown'});
  var no=rows.filter(function(r){return r.fit==='no'});
  var show=rows.filter(function(r){return C.all||r.fit!=='no'});
  var noP=CAT.models.filter(function(m){return !m.ptot}).length;
  var apiOnly=CAT.models.filter(function(m){return !m.ptot&&m.access==='api_only'}).length;

  var sum;
  if(fit.length){
    var big=fit[0];
    var cand=fit.filter(function(r){return r.m.ptot>=7e9&&r.fit==='yes'}).sort(function(a,b){return b.toks-a.toks});
    var fast=cand.length?cand[0]:null;
    sum='On <b>'+C.n+'× '+esc(C.hw.name)+'</b> ('+by(cap)+') with weights <b>'+esc(QUANT[C.q].name)+'</b> and <b>'+ctxLabel(C.ctx)+'</b> context: <b>'+fit.length+' of '+rows.length+'</b> sized models fit. Largest that fits: <a href="'+Z.link('model',big.m.slug+'/ov')+'">'+esc(big.m.slug)+'</a> ('+num(big.m.ptot)+' params, '+by(big.need)+'). Fastest above 7B: '+(fast?'<a href="'+Z.link('model',fast.m.slug+'/ov')+'">'+esc(fast.m.slug)+'</a> at ≈'+tk(fast.toks)+' tok/s':'none with a recorded KV cache')+'.'+(unk.length?' '+unk.length+' more fit only if their unrecorded KV cache fits.':'');
  }else{
    var small=rows[rows.length-1];
    sum='On <b>'+C.n+'× '+esc(C.hw.name)+'</b> ('+by(cap)+') with weights <b>'+esc(QUANT[C.q].name)+'</b> and <b>'+ctxLabel(C.ctx)+'</b> context <b>nothing sized fits</b>'+(small?'; the smallest sized model, <a href="'+Z.link('model',small.m.slug+'/ov')+'">'+esc(small.m.slug)+'</a> ('+num(small.m.ptot)+' params), needs '+by(small.need):'')+'.';
  }
  var miss='Sized <b>'+rows.length+'</b> of '+CAT.models.length+' models: '+noP+' have no parameter count recorded'+(apiOnly?' ('+apiOnly+' API-only)':'')+', '+(broken.length?broken.length+' with an implausible total ('+broken.map(function(m){return esc(m.slug)}).join(', ')+'), ':'')+unk.length+' sized models have no attention geometry'+(errs.length?', '+errs.length+' could not be computed':'')+'. Not-sized models cannot be placed on a GPU; they are left out, not guessed.';

  el.innerHTML='<section class="panel detail"><h2>GPU fit</h2>'+
    '<p style="color:var(--mute);max-width:85ch;margin:4px 0 12px">What runs on a given GPU, at a chosen weight precision and context, and the decode speed the memory bus allows. Every figure comes from the same serving calculation as Compare (<span class="mono">zoo report fit</span>); a missing record is shown as missing.</p>'+
    controls(C,HW,{no:no.length})+
    '<p style="font-size:15px;max-width:95ch;margin:0 0 10px">'+sum+'</p>'+
    '<div class="stats" style="margin:8px 0">'+[[fit.length,'fit (incl. KV unknown)'],[unk.length,'KV not recorded'],[no.length,'too big'],[rows.length,'sized models'],[CAT.models.length-rows.length,'not sized (no parameter count)']].map(function(x){return '<div class="stat"><b>'+x[0]+'</b><span>'+x[1]+'</span></div>'}).join('')+'</div>'+
    '<p style="color:var(--mute);font-size:12px;margin:0 0 10px">'+miss+'</p>'+
    '<h3 class="h3">'+show.length+' models <small>largest first; '+(C.all?'including the ones that do not fit':'only what fits or might fit')+'. Click a row for its memory breakdown.</small></h3>'+
    '<div id="gputable"></div>'+
    '<div class="note" style="font-size:12px;margin-top:14px"><b>Method.</b> '+esc((F.assumptions||[]).join(' '))+' "As published" uses the real checkpoint bytes; bf16, fp8 and 4-bit re-size the weights as total params × 2, 1 or 0.5 bytes (real 4-bit files carry ~0.55–0.6 with scales, so 4-bit is a floor). It is a ceiling, not a measurement: it ignores prefill, tensor-parallel all-reduce and kernel efficiency. <span class="mono">≤</span> marks a bound (no attention geometry); <span class="mono">*</span> marks a context longer than the model\'s recorded maximum, whose KV is extrapolated. GPU specs are the registry <span class="mono">hardware</span> table. GB means 10<sup>9</sup> bytes.</div></section>';

  wire(el,C);
  table(Z.$('#gputable',el),show,C);
  var sel=C.model?rows.filter(function(r){return r.m.slug===C.model})[0]:null;
  if(C.model&&!sel){
    var mm=CAT.models.filter(function(m){return m.slug===C.model})[0];
    el.insertAdjacentHTML('beforeend','<div class="empty" style="margin-top:12px">'+(mm?'<b>'+esc(mm.slug)+'</b> has no usable parameter total in the registry, so it cannot be sized.':'No model with slug <span class="mono">'+esc(C.model)+'</span> in the catalogue.')+'</div>');
  }else if(sel){
    breakdown(el,C,HW,sel.m);
  }
}

Z.view('gpu',{title:'GPU fit',nav:true,render:function(el,arg,P){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading GPU specs…</div></section>';
  return Promise.all([Z.data.catalog(),Z.data.hardware()]).then(function(a){
    if(!a[1]||!a[1].length){el.innerHTML='<section class="panel detail"><div class="empty">No GPU specs available.</div></section>';return}
    var C=cfg(P,a[1]);
    el.innerHTML='<section class="panel detail"><div class="empty">Computing…</div></section>';
    var slugs=a[0].models.filter(function(m){return m.ptot&&m.ptot>=1e6}).map(function(m){return m.slug});
    return fitAll(slugs,C,C.hw.name).then(function(F){draw(el,a[0],a[1],P,F)}).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">Serving calculation unavailable: '+esc(e.message)+'</div></section>'});
  });
}});
})();
