/* gpu.js: what runs on my GPU, and how fast? Route: #/gpu?hw=<name>&quant=bf16|fp8|q4&ctx=<tokens>&n=1|2|4|8&model=<slug>&all=1
   Weights = total params x bytes/param; KV = recorded bytes/token x ctx; + recurrent state where recorded; +10% overhead.
   Decode tok/s = n x bandwidth x 0.80 / bytes read per token (batch 1, memory-bound roofline: py/physics.py).
   Nothing is guessed: a model with no recorded KV cache shows "KV ?" and a bound, never a zero. */
(function(){
'use strict';
var Z=window.Z;if(!Z)return;
var esc=Z.esc,num=Z.fmt.params;

var QUANT={bf16:{bpp:2,name:'bf16 / fp16'},fp8:{bpp:1,name:'fp8'},q4:{bpp:0.5,name:'4-bit'}};
var CTXS=[4096,32768,131072],NGS=[1,2,4,8];
var BW_EFF=0.8,OVERHEAD=0.1,TIGHT=0.9;            /* physics.py assumptions: bw_eff 0.80; tight = >90% of memory */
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

/* ---------- model facts ---------- */
function pval(m,k){var a=m.params||[];for(var i=0;i<a.length;i++)if(a[i].key===k)return a[i].val;return null}
function kvOf(m){
  var rep=pval(m,'kv_bytes_per_token_reported'),calc=pval(m,'kv_cache_bytes_per_token'),st=pval(m,'state_bytes_per_sequence');
  var kv=rep!=null&&isFinite(+rep)&&+rep>0?+rep:(calc!=null&&isFinite(+calc)&&+calc>0?+calc:null);
  return {kv:kv,src:kv==null?null:(rep!=null&&+rep>0?'kv_bytes_per_token_reported':'kv_cache_bytes_per_token'),state:st!=null&&isFinite(+st)&&+st>0?+st:0};
}
function sizing(m,bpp,ctx,cap){
  var W=m.ptot*bpp,kv=kvOf(m),kvb=kv.kv==null?null:kv.kv*ctx,known=W+(kvb||0)+kv.state,need=known*(1+OVERHEAD);
  var fill=need/cap,fit=need>cap?'no':fill>TIGHT?'tight':'yes';
  if(kvb==null&&fit!=='no')fit='unknown';          /* weights alone fit: the KV cache decides, and it is not recorded */
  return {w:W,kv:kvb,kvTok:kv.kv,kvSrc:kv.src,state:kv.state,known:known,need:need,cap:cap,fill:fill,fit:fit};
}
function speed(m,bpp,ctx,n,bw){
  var kv=kvOf(m),act=m.active||m.ptot,moe=!!(m.facts&&m.facts.is_moe);
  var perTok=act*bpp+(kv.kv==null?0:kv.kv*ctx)+2*kv.state;   /* kv_read: KV read + recurrent state read&write */
  var bps=n*bw*1e12*BW_EFF;
  return {toks:bps/perTok,perTok:perTok,act:act,bps:bps,bound:kv.kv==null||(moe&&!m.active)};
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
  var T={yes:['p-open','fits','needs '+by(r.need)+' of '+by(r.cap)],
    tight:['p-partial','tight','needs '+by(r.need)+' of '+by(r.cap)+': over '+Math.round(TIGHT*100)+'% of memory'],
    no:['p-closed','won\'t fit','needs '+by(r.need)+', has '+by(r.cap)+': over by '+by(r.need-r.cap)],
    unknown:['p-na','KV ?','weights + overhead = '+by(r.known)+' fit in '+by(r.cap)+'; no KV cache record, so the total is unknown']};
  var t=T[r.fit];
  return '<span class="pill '+t[0]+'" title="'+esc(t[2])+'">'+esc(t[1])+'</span>';
}
function rowH(r,C){
  var m=r.m,cl=Z.cls(m),pct=Math.max(1.5,Math.min(100,r.need/r.cap*100));
  var col=r.fit==='no'?'var(--closed)':r.fit==='tight'?'var(--part)':r.fit==='unknown'?'var(--na)':'var(--open)';
  var moe=m.facts&&m.facts.is_moe;
  var act=m.active?num(m.active)+' active':moe?'active ?':'all active';
  var ml=['weights '+num(m.ptot)+' × '+C.bpp+' B/param = '+by(r.w),
    r.kv!=null?'KV '+r.kvTok+' B/token × '+C.ctx+' = '+r.kv.toFixed(0)+' B × '+C.ctx+' = '+by(r.kv)+' ('+r.kvSrc+')':'KV cache: not recorded, so not counted (never guessed)'];
  if(r.state)ml.push('recurrent state '+by(r.state));
  ml.push('overhead 10% = '+by(r.known*OVERHEAD));
  ml.push('total '+by(r.need)+' of '+by(r.cap)+' ('+Math.round(r.fill*100)+'%)');
  var sl=['reads '+by(r.sp.perTok)+' per token',
    'weights read '+by(r.sp.act*C.bpp)+(r.kv!=null?' + KV read '+by(r.kvTok*C.ctx):' + KV read ? (not recorded)')+(r.state?' + 2× state '+by(2*r.state):''),
    'bandwidth '+C.n+'× '+C.hw.mem_bandwidth_tbs+' TB/s × '+Math.round(BW_EFF*100)+'% = '+(r.sp.bps/1e12).toFixed(2)+' TB/s',
    '≈ '+tk(r.sp.toks)+' tok/s'+(r.sp.bound?' (upper bound)':''),
    'memory-bound ceiling; prefill and compute limits are not included'];
  var kmax=m.ctx&&C.ctx>m.ctx?'<sup style="color:var(--na)" title="'+esc('The chosen context ('+C.ctx+') is longer than the model\'s recorded maximum ('+m.ctx+'); its KV size is extrapolated.')+'">*</sup>':'';
  return '<tr data-slug="'+esc(m.slug)+'" style="cursor:pointer'+(C.model===m.slug?';background:var(--soft);box-shadow:inset 3px 0 0 var(--accent)':'')+'">'+
    '<td><a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(m.slug)+'</a>'+(moe?' <span class="pill p-na" title="mixture of experts: only the active experts are read per token">MoE</span>':'')+'</td>'+
    '<td><span class="pill '+cl.c+'" title="'+esc(cl.d)+'">'+esc(SHORT[m.cls]||cl.t)+'</span></td>'+
    '<td class="num" style="text-align:left">'+num(m.ptot)+'<br><small style="color:var(--mute)">'+act+'</small></td>'+
    '<td class="num" style="text-align:left" title="'+esc(ml.join('\n'))+'"><b>'+by(r.need)+'</b>'+kmax+' <small style="color:var(--mute)">/ '+by(r.cap)+'</small>'+
      '<div class="share" style="margin-top:4px;background:var(--na-bg)" title="'+esc(r.fit==='unknown'?'known bytes only; KV cache unknown':'memory needed of memory available')+'"><i style="width:'+pct.toFixed(1)+'%;background:'+col+'"></i></div>'+
      '<small style="color:var(--mute)">'+(r.fit==='unknown'?'known only · '+Math.round(r.fill*100)+'%':'uses '+Math.round(r.fill*100)+'%')+'</small></td>'+
    '<td class="num" style="text-align:left" title="'+esc(sl.join('\n'))+'"><b'+(r.sp.bound?' style="color:var(--mute)"':'')+'>'+(r.sp.bound?'≤ ':'')+tk(r.sp.toks)+'</b></td>'+
    '<td>'+fitPill(r)+'</td></tr>';
}
function table(el,rows,C){
  el.innerHTML='<div class="tw"><table><thead><tr><th>Model</th><th>Openness</th><th>Params <small>total / active</small></th><th>Memory needed vs available</th><th>Est. decode tok/s</th><th>Fits</th></tr></thead><tbody>'+
    rows.map(function(r){return rowH(r,C)}).join('')+'</tbody></table></div>';
  el.querySelectorAll('tr[data-slug]').forEach(function(tr){
    tr.onclick=function(e){if(e.target.closest&&e.target.closest('a,button,input'))return;Z.setParams({model:tr.dataset.slug});Z.refresh()};
  });
}

/* ---------- one model against every GPU ---------- */
function breakdown(el,C,HW,m){
  var s=sizing(m,C.bpp,C.ctx,C.n*C.hw.memory_gb*1e9);
  
  var rows=HW.map(function(h){
    var c=C.n*h.memory_gb*1e9,z=sizing(m,C.bpp,C.ctx,c),parts=[];
    parts.push({v:z.w/1e9,color:'c3',title:'weights ('+QUANT[C.q].name+')'});
    if(z.kv!=null)parts.push({v:z.kv/1e9,color:'c1',title:'KV cache @ '+ctxLabel(C.ctx)});
    if(z.state)parts.push({v:z.state/1e9,color:'c5',title:'recurrent state'});
    parts.push({v:(z.known*OVERHEAD)/1e9,color:'mute',title:'10% overhead'});
    if(z.fit==='no')parts.push({v:(z.need-c)/1e9,color:'neg',title:'over capacity'});
    else parts.push({v:Math.max(0,(c-z.need)/1e9),color:'mid',title:'headroom'});
    return {label:C.n+'× '+h.name+' · '+by(c)+(h.name===C.hw.name?' · selected':'')+' · '+(z.fit==='no'?'over by '+by(z.need-c):z.fit==='unknown'?'KV ?':z.fit==='tight'?'fits (tight)':'fits'),
      parts:parts,fit:z.fit,need:z.need,cap:c};
  }).sort(function(a,b){return a.cap-b.cap||a.label.localeCompare(b.label)});
  var fits=rows.filter(function(r){return r.fit==='yes'||r.fit==='tight'}).length;
  var tight=rows.filter(function(r){return r.fit==='tight'}).length;
  var kvs=kvOf(m);
  function card(v,l,t){return '<div title="'+esc(t||'')+'"><small>'+esc(l)+'</small><span class="mono">'+v+'</span></div>'}
  var h='<h3 class="h3">Breakdown: <a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(m.slug)+'</a> <small>'+QUANT[C.q].name+' · '+ctxLabel(C.ctx)+' context · '+C.n+'× GPU · batch 1</small> <button class="chip" id="clear-model" style="margin-left:auto">clear breakdown</button></h3>';
  h+='<div class="kv">'+
    card(by(s.w),'weights','total params '+num(m.ptot)+' × '+C.bpp+' B/param')+
    card(kvs.kv==null?'KV ?':by(s.kv),'KV cache @ '+ctxLabel(C.ctx),kvs.kv==null?'No KV bytes per token recorded: not guessed':kvs.kv+' B/token ('+kvs.src+')')+
    (s.state?card(by(s.state),'recurrent state','state_bytes_per_sequence, read and written per token'):'')+
    card(by(s.known*OVERHEAD),'10% overhead','runtime, allocator and fragmentation reserve')+
    card('<b>'+by(s.need)+'</b>','total needed',kvs.kv==null?'Lower bound: the KV cache is not included':'Weights + KV + state + overhead')+
    card(by(s.cap),'on '+C.n+'× '+C.hw.name,C.hw.memory_gb+' GB each')+'</div>';
  h+='<p style="color:var(--mute);font-size:12px;margin:6px 0">At this quantization and context it fits on <b>'+fits+' of '+HW.length+'</b> GPUs ('+tight+' tight). Bars end at the GPU\'s memory when it fits; the red tail is the deficit. A grey "KV ?" row is a lower bound: that model has no KV cache record.</p><div id="gpubars"></div>';
  el.insertAdjacentHTML('beforeend','<section class="panel detail" style="margin-top:12px">'+h+'</section>');
  var cl=Z.$('#clear-model',el);if(cl)cl.onclick=function(){Z.setParams({model:''});Z.refresh()};
  if(chart&&chart.destroy)chart.destroy();
  chart=Z.chart.bars(Z.$('#gpubars',el),{
    rows:rows,stacked:true,xLabel:'GB (1e9 bytes)',
    legend:[{label:'weights',color:'c3'},{label:'KV cache',color:'c1'},{label:'recurrent state',color:'c5'},{label:'overhead 10%',color:'mute'},{label:'headroom',color:'mid'},{label:'over capacity',color:'neg'}]
  });
  return rows;
}

/* ---------- view ---------- */
function draw(el,CAT,HW,P){
  var C=cfg(P,HW);
  if(!C.hw){el.innerHTML='<div class="empty">The registry has no GPU specs (the <span class="mono">hardware</span> table is empty).</div>';return}
  if(chart&&chart.destroy){chart.destroy();chart=null}
  var cap=C.n*C.hw.memory_gb*1e9;
  var sized=CAT.models.filter(function(m){return m.ptot&&m.ptot>=1e6});
  var broken=CAT.models.filter(function(m){return m.ptot&&m.ptot<1e6});
  var rows=sized.map(function(m){var s=sizing(m,C.bpp,C.ctx,cap);s.m=m;s.sp=speed(m,C.bpp,C.ctx,C.n,C.hw.mem_bandwidth_tbs);return s});
  rows.sort(function(a,b){return b.m.ptot-a.m.ptot||a.m.slug.localeCompare(b.m.slug)});
  var fit=rows.filter(function(r){return r.fit==='yes'||r.fit==='tight'});
  var tight=rows.filter(function(r){return r.fit==='tight'});
  var unk=rows.filter(function(r){return r.fit==='unknown'});
  var no=rows.filter(function(r){return r.fit==='no'});
  var show=rows.filter(function(r){return C.all||r.fit!=='no'});
  var noP=CAT.models.filter(function(m){return !m.ptot}).length;
  var apiOnly=CAT.models.filter(function(m){return !m.ptot&&m.access==='api_only'}).length;
  var kvMissing=sized.filter(function(m){return kvOf(m).kv==null}).length;

  /* summary: counts with their denominators, never a share without an n */
  var sum;
  if(fit.length){
    var big=fit[0];                                     /* rows are size-descending */
    var cand=fit.filter(function(r){return r.m.ptot>=7e9}).sort(function(a,b){return b.sp.toks-a.sp.toks});
    var fast=cand.length?cand[0]:null;
    sum='On <b>'+C.n+'× '+esc(C.hw.name)+'</b> ('+by(cap)+') at <b>'+QUANT[C.q].name+'</b> ('+C.bpp+' B/param) and <b>'+ctxLabel(C.ctx)+'</b> context: <b>'+fit.length+' of '+rows.length+'</b> sized models fit'+(tight.length?' ('+tight.length+' tight, over '+Math.round(TIGHT*100)+'% of memory)':'')+'. Largest that fits: <a href="'+Z.link('model',big.m.slug+'/ov')+'">'+esc(big.m.slug)+'</a> ('+num(big.m.ptot)+' params, '+by(big.need)+'). Fastest above 7B: '+(fast&&!fast.sp.bound?'<a href="'+Z.link('model',fast.m.slug+'/ov')+'">'+esc(fast.m.slug)+'</a> at ≈'+tk(fast.sp.toks)+' tok/s':'no exact figure (KV cache not recorded for the candidates)')+'.'+(unk.length?' '+unk.length+' more fit only if their unrecorded KV cache fits.':'');
  }else{
    var small=rows[rows.length-1];
    sum='On <b>'+C.n+'× '+esc(C.hw.name)+'</b> ('+by(cap)+') at <b>'+QUANT[C.q].name+'</b> and <b>'+ctxLabel(C.ctx)+'</b> context <b>nothing sized fits</b>'+(small?'; the smallest sized model, <a href="'+Z.link('model',small.m.slug+'/ov')+'">'+esc(small.m.slug)+'</a> ('+num(small.m.ptot)+' params), needs '+by(small.need):'')+'.';
  }
  var miss='Sized <b>'+rows.length+'</b> of '+CAT.models.length+' models: '+noP+' have no parameter count recorded'+(apiOnly?' ('+apiOnly+' API-only)':'')+', '+broken.length+' has a broken total ('+broken.map(function(m){return esc(m.slug)}).join(', ')+'), '+kvMissing+' sized models have no KV bytes per token. Not-sized models cannot be placed on a GPU; they are left out, not guessed.';

  el.innerHTML='<section class="panel detail"><h2>GPU fit</h2>'+
    '<p style="color:var(--mute);max-width:85ch;margin:4px 0 12px">What runs on a given GPU, at a chosen quantization and context, and the decode speed the memory bus allows. Sizes come from recorded parameter totals and recorded KV bytes per token; a missing record is shown as missing.</p>'+
    controls(C,HW,{no:no.length})+
    '<p style="font-size:15px;max-width:95ch;margin:0 0 10px">'+sum+'</p>'+
    '<div class="stats" style="margin:8px 0">'+[[fit.length,'fit'],[tight.length,'tight (>'+Math.round(TIGHT*100)+'%)'],[unk.length,'KV not recorded'],[no.length,'too big'],[rows.length,'sized models'],[CAT.models.length-rows.length,'not sized']].map(function(x){return '<div class="stat"><b>'+x[0]+'</b><span>'+x[1]+'</span></div>'}).join('')+'</div>'+
    '<p style="color:var(--mute);font-size:12px;margin:0 0 10px">'+miss+'</p>'+
    '<h3 class="h3">'+show.length+' models <small>largest first; '+(C.all?'including the ones that do not fit':'only what fits or might fit')+'. Click a row for its memory breakdown.</small></h3>'+
    '<div id="gputable"></div>'+
    '<div class="note" style="font-size:12px;margin-top:14px"><b>Method.</b> Weights = total parameters × bytes per parameter ('+QUANT.bf16.bpp+' for bf16/fp16, '+QUANT.fp8.bpp+' for fp8, '+QUANT.q4.bpp+' for 4-bit; real 4-bit files carry ~0.55–0.6 with scales, so q4 is a floor). KV = recorded bytes per token × context, from <span class="mono">kv_bytes_per_token_reported</span> (published) or <span class="mono">kv_cache_bytes_per_token</span> (computed); recurrent <span class="mono">state_bytes_per_sequence</span> is added where recorded. 10% overhead covers the runtime and allocator. Decode tok/s is the roofline at batch 1, memory-bound: n × bandwidth × 0.80 ÷ (active params × bytes/param + KV bytes read per token + 2 × state). It ignores prefill, compute limits, batching, tensor-parallel all-reduce, KV quantization and kernel efficiency, so it is a ceiling, not a measurement. <span class="mono">≤</span> marks a bound (KV cache or MoE active split not recorded); <span class="mono">*</span> marks a context longer than the model\'s recorded maximum, whose KV is extrapolated. GPU specs are the registry <span class="mono">hardware</span> table: vendor datasheets where recorded, otherwise estimates (hover a GPU name for its source line). GB means 10<sup>9</sup> bytes, as in <span class="mono">physics.py</span>.</div></section>';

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
    draw(el,a[0],a[1],P);
  });
}});
})();
