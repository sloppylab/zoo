/* recipe_card.js: one full recipe card per small reference model (owner goal 1: reproduce a small model end to end).
   Route: #/recipe-card/<slug>.  Data: GET /api/recipe-card?slug= (py/recipe_card_api.py: config.json fields, tokenizer, stages, mixes, compute),
   GET /api/recipe-cards (model list).  Every value carries its source link (paper anchor, model card, config.json); a gap is a red "unknown".
   Export: elbowgrease preset + train args as JSON / YAML / Python (elbowgrease/model.py Config, train.py CLI).  Estimate: RTX 4090 fit and time (assumptions editable). */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var DOM={web:'var(--c1)',code:'var(--c2)',math:'var(--c3)',science:'var(--c5)',reference:'var(--c6)',reasoning:'var(--c8)',synthetic:'var(--c7)',other:'var(--na)'};
var CSS='<style>.rc-unk{color:var(--closed);font-weight:600;white-space:nowrap}.rc-unk.chk{font-weight:500}.rc-src{font-size:11px;color:var(--mute);margin-left:6px;text-decoration:none;white-space:nowrap}a.rc-src:hover{color:var(--accent)}'+
 '.rc-der{color:var(--part);font-size:11px;margin-left:4px}.rc-reg{color:var(--part);font-size:11px;margin-left:6px}.rc-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:8px;margin:10px 0}'+
 '.rc-tile{border:1px solid var(--line);border-radius:6px;padding:8px 10px;background:var(--panel)}.rc-tile b{display:block;font-family:var(--font-mono);font-size:18px;font-weight:500}.rc-tile span{font-size:12px;color:var(--mute)}'+
 '.rc-tl{display:flex;height:34px;gap:2px;margin:8px 0;border-radius:6px;overflow:hidden}.rc-tl a{display:flex;align-items:center;justify-content:center;font-size:11px;color:#fff;text-decoration:none;min-width:34px;overflow:hidden;white-space:nowrap}'+
 '.rc-cal label{display:flex;flex-direction:column;gap:3px;font-size:12px;color:var(--mute)}.rc-cal input[type=number]{width:120px}.rc-cal .row{display:flex;gap:16px;flex-wrap:wrap;margin:8px 0}'+
 '.rc-mem{display:flex;height:22px;border-radius:5px;overflow:hidden;background:var(--soft);border:1px solid var(--line);margin:6px 0}.rc-mem i{display:block;height:100%}'+
 '.rc-pre{background:var(--soft);border:1px solid var(--line);border-radius:6px;padding:10px;font-size:12px;max-height:340px;overflow:auto;white-space:pre}'+
 '.rc-ok{color:var(--open);font-weight:600}.rc-bad{color:var(--closed);font-weight:600}details.rc summary{cursor:pointer;color:var(--mute);margin:8px 0}</style>';

/* ---- source links */
function srcLabel(u){
  if(!u)return '';var m;
  if((m=u.match(/arxiv\.org\/abs\/([\w.]+)/)))return 'arXiv '+m[1];
  if(/huggingface\.co\/datasets\//.test(u))return 'HF dataset';
  if(/config\.json/.test(u))return 'config.json';
  if(/huggingface\.co\/blog/.test(u))return 'HF blog';
  if(/huggingface\.co/.test(u))return 'HF card';
  if(/github\.com/.test(u))return 'GitHub';
  return u.replace(/^https?:\/\/(www\.)?/,'').split('/')[0];
}
function src(s){
  if(!s)return '';var w=[s.where,s.note].filter(Boolean).join(' · '),lab=(srcLabel(s.url)+(s.where&&s.url&&/arxiv|blog/.test(s.url)?' '+s.where:'')).trim()||s.where||'source';
  var t=esc(w||lab);
  return s.url?'<a class="rc-src" href="'+esc(s.url)+'" target="_blank" rel="noopener" title="'+t+'">↗ '+esc(lab)+'</a>':'<span class="rc-src" title="'+t+'">ƒ '+esc(lab)+'</span>';
}
function unk(why,chk){return '<span class="rc-unk'+(chk?' chk':'')+'" title="'+esc(why||'no source in the registry or the checked papers')+'">⚠ '+(chk?'not published':'unknown')+'</span>'}
function fmtLr(x){return x==null?'':x===0?'0':Z.sciText?Z.sciText(x,2):x.toExponential(1)}
function fmtVal(key,v){
  if(typeof v!=='number')return esc(String(v));
  if(key==='tokens'||key==='batch_tokens')return '<b>'+Z.fmt.params(v)+'</b> <small style="color:var(--mute)">'+v.toLocaleString('en-US')+'</small>';
  if(key==='lr_peak'||key==='lr_min')return '<b>'+fmtLr(v)+'</b>';
  if(key==='seq_len'||key==='steps'||key==='warmup_steps'||key==='gpu_hours')return '<b>'+v.toLocaleString('en-US')+'</b>';
  return '<b>'+esc(String(v))+'</b>';
}
function cell(key,e,unit){
  if(!e||e.v==null)return unk(e&&e.src?('checked, not published: '+[e.src.where,e.src.note].filter(Boolean).join(' · ')):null,e&&e.checked)+(e&&e.src?src(e.src):'');
  var s=fmtVal(key,e.v)+(unit&&typeof e.v==='number'&&key!=='tokens'&&key!=='batch_tokens'&&key!=='lr_peak'&&key!=='lr_min'?' <small style="color:var(--mute)">'+esc(unit)+'</small>':'')+src(e.src);
  if(e.layer==='derived')s+='<span class="rc-der" title="computed from other rows">ƒ derived</span>';
  if(e.registry!=null)s+='<span class="rc-reg" title="the registry table training_stages holds a different value; the paper/card value is shown">≠ registry '+esc(String(e.registry))+'</span>';
  return s;
}
function openChip(m){var c=Z.cls({cls:m.openness_class});return '<span class="pill '+c.c+'" title="'+esc(c.d)+'">'+esc(c.t)+'</span>'}

/* ---- sections */
function tiles(D){
  var m=D.model,C=D.compute,s1=D.stages[0];
  function t(v,l,h){return '<div class="rc-tile">'+(h?'<a href="'+esc(h)+'" style="text-decoration:none;color:inherit">':'')+'<b>'+v+'</b><span>'+l+'</span>'+(h?'</a>':'')+'</div>'}
  return '<div class="rc-grid">'+t(m.params_total?Z.fmt.params(m.params_total):unk(),'parameters (N)')+t(C.d?Z.fmt.params(C.d)+(C.d_partial?'+':''):unk(),'training tokens (D)'+(C.d_partial?' (known stages only)':''))+
    t(C.flops?Z.sciText(C.flops,2):unk(),'FLOPs = 6 · N · D')+t(s1&&s1.fields.seq_len.v?s1.fields.seq_len.v.toLocaleString('en-US'):unk(),'sequence length, stage 1')+
    t(D.stages.length||unk(),'pre-training stages')+t('<span class="rc-ok">'+D.counts.known+'</span> / <span class="rc-bad">'+D.counts.unknown+'</span>','values sourced / unknown')+'</div>';
}
function cv(c){var x=c.v;
  if(x===null||x==='null')return '<span style="color:var(--mute)">none</span>';
  if(typeof x==='boolean'||(typeof x==='string'&&/^(true|false)$/i.test(x))||((x===0||x===1||x==='0'||x==='1')&&/tied|residual|bias|norm$/i.test(c.label)))return (x===true||x==='true'||x===1||x==='1')?'yes':'no';
  if(typeof x==='object')return '<b>'+esc(JSON.stringify(x))+'</b>';
  var n=+x;if(typeof x==='number'||(typeof x==='string'&&x!==''&&isFinite(n)&&/^[-\d.e+]+$/i.test(x))){if(n!==0&&Math.abs(n)<0.01)return '<b>'+n.toExponential(0).replace('e-','e−')+'</b>';return '<b>'+esc(String(n))+'</b>'}
  return '<b>'+esc(String(x))+'</b>'}
function archSec(D){
  var A=D.arch,h='<h3 class="h3">Architecture <small>'+(A.have_config?'config.json fields, each linked to the file':'no config.json stored')+'</small></h3>';
  h+=Z.tbl(['Field','Value','Source'],A.check.map(function(c){
    var v=c.present?(c.absent?'<span style="color:var(--mute)">not set</span>':cv(c)):unk();
    return '<tr><td>'+esc(c.label)+'</td><td>'+v+(c.derived?'<span class="rc-der" title="derived">ƒ derived</span>':'')+'</td><td>'+(c.src?src(c.src):'')+'</td></tr>'}));
  if(A.config){
    var ks=Object.keys(A.config).sort();
    h+='<details class="rc"><summary>All '+ks.length+' config.json fields</summary>'+Z.tbl(['Key','Value'],ks.map(function(k){var v=A.config[k];return '<tr><td><code>'+esc(k)+'</code></td><td>'+esc(typeof v==='object'?JSON.stringify(v):String(v))+'</td></tr>'}))+'<p class="sx">Source: '+src({url:A.config_url,where:'raw config.json as fetched'})+'</p></details>';
  }
  if(A.specs.length)h+='<details class="rc"><summary>Registry specs ('+A.specs.length+', config + safetensors header + derived)</summary>'+Z.tbl(['Group','Spec','Value','Source'],A.specs.map(function(p){return '<tr><td>'+esc(p.group)+'</td><td>'+esc(p.label||p.key)+'</td><td>'+esc(String(p.v))+(p.unit?' <small style="color:var(--mute)">'+esc(p.unit)+'</small>':'')+'</td><td>'+src(p.src)+'</td></tr>'}))+'</details>';
  return h;
}
function tokSec(D){
  return '<h3 class="h3">Tokenizer</h3>'+Z.tbl(['Field','Value','Source'],D.tokenizer.map(function(t){return '<tr><td>'+esc(t.label)+'</td><td>'+(t.v==null?unk():'<b>'+esc(typeof t.v==='number'?t.v.toLocaleString('en-US'):String(t.v))+'</b>')+'</td><td>'+(t.src?src(t.src):'')+'</td></tr>'}));
}
function licChip(c){
  var l=c.lic;if(!l)return unk('licence not recorded for this component');
  var ok=/^(odc-by|apache|mit|cc-by|cc0|bsd|odbl|pddl|cdla)/i.test(l);
  return '<span class="vchip" style="'+(ok?'':'background:var(--part-bg);color:var(--part)')+'" title="'+(c.lic_of_mix?'licence of the mix card, not of the component':'component licence')+'">'+esc(l)+(c.lic_of_mix?' *':'')+'</span>';
}
function mixSec(S){
  var X=S.mix;if(!X)return '<p>'+unk('no data mix for this stage in the registry or the checked papers')+' data mix of this stage</p>';
  var cs=X.components.slice().sort(function(a,b){return (b.share_pct||-1)-(a.share_pct||-1)}),sum=cs.reduce(function(a,c){return a+(c.share_pct||0)},0),T=S.fields.tokens.v;
  var bar='<div role="img" aria-label="data mix" style="display:flex;height:16px;border-radius:5px;overflow:hidden;gap:1px;background:var(--soft)">'+cs.filter(function(c){return c.share_pct>0}).map(function(c){return '<span title="'+esc(c.name+' '+c.share_pct+'%')+'" style="width:'+(100*c.share_pct/Math.max(sum,100)).toFixed(3)+'%;background:'+(DOM[c.dom]||DOM.other)+'"></span>'}).join('')+'</div>';
  var rows=cs.map(function(c){
    var t=c.tokens!=null?c.tokens:(c.share_pct!=null&&T?c.share_pct/100*T:null);
    return '<tr><td>'+(c.child_id?'<a href="'+esc(Z.link('dataset',c.child_id))+'">'+esc(c.name)+'</a>':esc(c.name))+(c.note?'<br><small style="color:var(--mute)">'+esc(String(c.note).slice(0,140))+'</small>':'')+'</td>'+
      '<td class="num">'+(c.share_pct==null?unk():c.share_pct.toFixed(c.share_pct<1?2:1)+'%')+'</td><td class="num">'+(t==null?unk():Z.fmt.params(t)+(c.tokens==null?' <small style="color:var(--mute)" title="share x stage tokens">est</small>':''))+'</td><td>'+licChip(c)+'</td><td>'+src(c.src)+'</td></tr>'}).join('');
  var unkn=cs.filter(function(c){return c.share_pct==null}).length;
  return bar+Z.tbl(['Component','>Share','>Tokens','Licence','Source'],[rows])+'<p class="sx">'+cs.length+' components, shares sum to '+sum.toFixed(1)+'%'+(unkn?', '+unkn+' without a published share':'')+'. Mix source: '+esc(X.origin)+(X.id?' · <a href="'+esc(Z.link('dataset',X.id))+'">'+esc(X.name||'mix dataset')+'</a>':'')+'. * = licence of the mix card.</p>';
}
function stageSec(D){
  var S=D.stages;if(!S.length)return '<h3 class="h3">Training stages</h3><p>'+unk('no training stage recorded and none found in the checked papers')+'</p>';
  var tot=S.reduce(function(a,s){return a+(s.overlap?0:(s.fields.tokens.v||0))},0)||1,cols=['var(--c1)','var(--c2)','var(--c3)','var(--c5)','var(--c6)','var(--c8)'];
  var h='<h3 class="h3">Training stages <small>total '+(D.compute.d?Z.fmt.params(D.compute.d)+' tokens':'unknown')+(D.compute.d_partial?' (at least; '+D.compute.d_unknown_stages+' stage'+(D.compute.d_unknown_stages>1?'s':'')+' without a token count)':'')+'</small></h3>';
  h+='<div class="rc-tl" role="img" aria-label="stage timeline">'+S.map(function(s,i){var t=s.fields.tokens.v,w=s.overlap?0:Math.max(t?100*t/tot:8,4);return w?'<a href="#rc-st'+s.order+'" style="width:'+w+'%;background:'+cols[i%cols.length]+'" title="stage '+s.order+' '+esc(s.name)+': '+(t?Z.fmt.params(t):'unknown tokens')+'">'+esc(s.name)+(t?' '+Z.fmt.params(t):'')+'</a>':''}).join('')+'</div>';
  S.forEach(function(s,i){
    h+='<div id="rc-st'+s.order+'" class="panel" style="margin:12px 0;border-left:4px solid '+cols[i%cols.length]+'"><h3 class="h3" style="margin-top:4px">Stage '+s.order+': '+esc(s.name)+(s.overlap?' <small>tokens counted inside the previous stage</small>':'')+'</h3>';
    var U={tokens:'',seq_len:'tokens',warmup_steps:'steps',steps:'steps',gpu_hours:'h'};
    h+=Z.tbl(['Setting','Value'],[['tokens','Tokens'],['steps','Optimizer steps'],['seq_len','Sequence length'],['batch_tokens','Global batch (tokens)'],['optimizer','Optimizer'],['betas','Adam betas'],['lr_peak','Peak LR'],['lr_min','Final LR'],['lr_schedule','LR schedule'],['warmup_steps','Warmup'],['weight_decay','Weight decay'],['grad_clip','Grad clip'],['precision','Precision'],['framework','Framework'],['hardware','Hardware'],['gpu_hours','GPU hours']].map(function(f){
      if((f[0]==='steps'||f[0]==='gpu_hours'||f[0]==='betas')&&s.fields[f[0]].v==null)return '';
      return '<tr><td>'+f[1]+'</td><td>'+cell(f[0],s.fields[f[0]],U[f[0]])+'</td></tr>'}).filter(Boolean));
    h+='<h3 class="h3 sec">Data mix</h3>'+mixSec(s)+'</div>';
  });
  return h;
}

/* ---- estimate (RTX 4090) */
var PEAK=165,GB=1e9,VRAM=24;
function human(sec){var d=sec/86400;if(d<1)return (sec/3600).toFixed(1)+' h';if(d<120)return d.toFixed(1)+' days';if(d<730)return (d/30.4).toFixed(1)+' months';return (d/365).toFixed(d/365<100?1:0)+' years'}
function estimate(D,P){
  var C=D.compute,cfg=D.arch.config||{},N=C.n,Dt=C.d;if(!N||!Dt)return null;
  var L=cfg.num_hidden_layers||cfg.n_layer||cfg.num_layers,d=cfg.hidden_size||cfg.n_embd,V=cfg.vocab_size;
  var states=16*N/GB,act=null,logits=null;
  if(L&&d&&V){var tok=P.micro,full=P.ckpt?(2*tok*L*d+34*tok*d):34*tok*L*d;act=full/GB;logits=tok*V*6/GB}
  var over=1.5,tot=states+(act||0)+(logits||0)+over,eff=P.peak*P.mfu,flops=6*N*Dt,sec=flops/(eff*1e12);
  return {states:states,act:act,logits:logits,over:over,tot:tot,fits:tot<=VRAM,eff:eff,flops:flops,sec:sec,cal:sec/86400*(24/P.win),tps:eff*1e12/(6*N),needsLD:!(L&&d&&V)};
}
function calcSec(D){
  var h='<h3 class="h3">Compute and RTX 4090 estimate</h3><p class="sx">Compute C = 6 · N · D with N = '+(D.compute.n?Z.fmt.params(D.compute.n)+' ('+esc(D.compute.n_src)+', embeddings included)':unk())+' and D = '+(D.compute.d?Z.fmt.params(D.compute.d):unk())+' '+src(D.compute.d_src)+'. The attention term and the vocabulary-logit term are not added (they are small for D this large).</p>';
  if(D.compute.reported.length)h+=Z.tbl(['Reported by','>Compute (FLOPs)','>GPU hours','Basis'],D.compute.reported.map(function(r){return '<tr><td>'+(r.source_url?'<a href="'+esc(r.source_url)+'" target="_blank" rel="noopener">'+esc(r.scope||'source')+'</a>':esc(r.scope||''))+'</td><td class="num">'+(r.compute_flop?Z.sciText(r.compute_flop,2):unk())+'</td><td class="num">'+(r.gpu_hours?Math.round(r.gpu_hours).toLocaleString('en-US'):'—')+'</td><td>'+esc(r.basis||'')+' '+esc(r.method||'')+'</td></tr>'}));
  h+='<div class="rc-cal panel" style="margin:10px 0"><div class="row"><label>Peak bf16 dense TFLOPS<input id="rc-peak" type="number" value="'+PEAK+'" min="1" step="1"></label><label>MFU (model FLOPs utilisation)<input id="rc-mfu" type="number" value="40" min="5" max="80" step="1"> %</label>'+
    '<label>GPU hours per day<input id="rc-win" type="number" value="14" min="1" max="24" step="1"></label><label>Micro-batch tokens<input id="rc-micro" type="number" value="8192" min="512" step="512"></label>'+
    '<label style="justify-content:flex-end"><span><input id="rc-ckpt" type="checkbox" checked> activation checkpointing</span></label></div><div id="rc-est"></div>'+
    '<p class="sx">Assumptions: RTX 4090 = 165 TFLOPS bf16 dense (tensor cores, fp32 accumulate; 330 is the sparse figure), 24 GB; 40% MFU is the plan figure for dense models (elbowgrease/PLAN_V1_TWO_MODELS.md, ~30% for MoE). Memory = 16 bytes per parameter (bf16 weights + bf16 grads + fp32 master + fp32 Adam m and v) + activations (34 bytes per token, layer and hidden unit without checkpointing; layer inputs only with it) + fp32 logits (micro-batch tokens x vocab x 6 bytes) + 1.5 GB CUDA context. GPU hours per day default 14 (the 08:00-22:00 window of the plan).</p></div>';
  return h;
}
function drawEst(D,el){
  var P={peak:+el.querySelector('#rc-peak').value||PEAK,mfu:(+el.querySelector('#rc-mfu').value||40)/100,win:+el.querySelector('#rc-win').value||14,micro:+el.querySelector('#rc-micro').value||8192,ckpt:el.querySelector('#rc-ckpt').checked};
  var E=estimate(D,P),o=el.querySelector('#rc-est');
  if(!E){o.innerHTML='<p>'+unk('needs parameters and training tokens')+' Estimate needs N and D.</p>';return}
  var seg=[['weights+grads+optimizer','var(--c1)',E.states],['activations','var(--c3)',E.act||0],['logits','var(--c5)',E.logits||0],['CUDA context','var(--na)',E.over]];
  var scale=Math.max(E.tot,VRAM);
  o.innerHTML='<div class="rc-mem" role="img" aria-label="memory use against 24 GB">'+seg.map(function(s){return '<i title="'+s[0]+' '+s[2].toFixed(1)+' GB" style="width:'+(100*s[2]/scale).toFixed(2)+'%;background:'+s[1]+'"></i>'}).join('')+'<i style="width:'+(100*Math.max(0,VRAM-E.tot)/scale).toFixed(2)+'%"></i></div>'+
    '<div class="stats"><div class="stat"><b class="'+(E.fits?'rc-ok':'rc-bad')+'">'+(E.fits?'fits':'does not fit')+'</b><span>'+E.tot.toFixed(1)+' of '+VRAM+' GB ('+E.states.toFixed(1)+' states, '+(E.act==null?'? ':E.act.toFixed(1))+' activations, '+(E.logits==null?'? ':E.logits.toFixed(1))+' logits)</span></div>'+
    '<div class="stat"><b>'+E.eff.toFixed(0)+'</b><span>effective TFLOPS</span></div><div class="stat"><b>'+(E.tps>=1e3?(E.tps/1e3).toFixed(0)+'k':E.tps.toFixed(0))+'</b><span>tokens / s</span></div>'+
    '<div class="stat"><b>'+human(E.sec)+'</b><span>continuous, 6·N·D = '+Z.sciText(E.flops,2)+'</span></div><div class="stat"><b>'+human(E.cal*86400)+'</b><span>at '+P.win+' h/day</span></div></div>'+
    (E.needsLD?'<p class="sx">'+unk('layers, hidden size or vocabulary missing')+' activation memory could not be estimated.</p>':'')+
    (E.fits?'':'<p class="sx">Does not fit as configured: weights, gradients and Adam states alone take '+E.states.toFixed(1)+' GB (limit 24 GB, about 1.4B parameters at 16 bytes each). Options: 8-bit optimizer states, offload, or a smaller model.</p>');
}

/* ---- export to elbowgrease */
function ebConfig(D){
  var cfg=D.arch.config||{},s1=D.stages[0],miss=[],diff=[],g=function(){for(var i=0;i<arguments.length;i++)if(cfg[arguments[i]]!=null)return cfg[arguments[i]];return null};
  var d=g('hidden_size','n_embd'),nh=g('num_attention_heads','n_head'),nl=g('num_hidden_layers','n_layer'),nkv=g('num_key_value_heads')||nh,ffn=g('intermediate_size','n_inner'),act=g('hidden_act','activation_function');
  var seq=s1&&s1.fields.seq_len.v||g('max_position_embeddings'),hd=g('head_dim')||(d&&nh?d/nh:null),rope=g('rope_theta','rotary_emb_base')||null;
  if(act&&!/silu|swish/i.test(act)){diff.push('activation '+act+' -> elbowgrease is SwiGLU only; ffn rescaled by 2/3 to keep the MLP parameter count ('+ffn+' -> '+Math.round(ffn*2/3)+')');ffn=Math.round(ffn*2/3)}
  var nm=(D.arch.check.filter(function(c){return c.key==='norm_type'})[0]||{}).v;if(nm&&nm!=='RMSNorm')diff.push('norm '+nm+' -> elbowgrease uses RMSNorm without parameters');
  if(cfg.tie_word_embeddings===false)diff.push('untied embeddings in the reference; elbowgrease always ties (fewer parameters: '+Z.fmt.params((cfg.vocab_size||0)*(d||0))+' less)');
  if(cfg.use_parallel_residual)diff.push('parallel residual in the reference; elbowgrease is sequential');
  if(cfg.rotary_pct!=null&&cfg.rotary_pct<1)diff.push('partial rotary ('+cfg.rotary_pct+') in the reference; elbowgrease rotates the full head');
  if(cfg.attention_bias)diff.push('attention bias in the reference; elbowgrease has none');
  if(cfg.sliding_window)diff.push('sliding-window attention in the reference; elbowgrease is full causal');
  if(/olmo2|qwen3/.test(cfg.model_type||'')===false)diff.push('elbowgrease always applies QK-norm; the reference does not (or it is unknown)');
  if(D.model.is_moe)diff.push('reference is MoE; this export is the dense shape only (n_exp = 0)');
  diff.push('optimizer: elbowgrease trains matrices with Muon and the rest with AdamW; the reference used AdamW. adam_lr is the reference peak LR, muon_lr is the elbowgrease default');
  diff.push('schedule: elbowgrease has one fixed WSD schedule (train.py wsd); the reference schedule is kept under reference_recipe');
  var P={vocab:g('vocab_size'),d:d,n_layer:nl,n_head:nh,n_kv:nkv,head_dim:hd,ffn:ffn,ctx:seq,rope_base:rope?+rope:10000,n_exp:0,topk:2,n_shared:1,bias_rate:0.001,z_coef:0.001};
  Object.keys(P).forEach(function(k){if(P[k]==null)miss.push(k)});
  var tk=D.compute.d||null,bt=s1&&s1.fields.batch_tokens.v,seqs=bt&&seq?Math.round(bt/seq):null,bs=seqs?Math.min(seqs,16):32,acc=seqs?Math.max(1,Math.round(seqs/bs)):1;
  var T={tokens:tk,bs:bs,accum:acc,ctx:seq,seed:1337,device:'cuda',muon_lr:0.02,adam_lr:s1&&s1.fields.lr_peak.v||0.002,ckpt_every:250,eval_every:250,bf16:1,fp8:false,data:'data/tok'};
  if(!tk)miss.push('train.tokens');
  var name='ref-'+D.model.slug.replace(/[^a-z0-9]+/g,'-');
  var rec={slug:D.model.slug,hf_id:D.model.hf_id,params_total:D.model.params_total,tokens_total:D.compute.d,flops_6ND:D.compute.flops,
    stages:D.stages.map(function(s){var o={order:s.order,name:s.name};Object.keys(s.fields).forEach(function(k){if(s.fields[k].v!=null)o[k]=typeof s.fields[k].v==='number'?+s.fields[k].v.toPrecision(8):s.fields[k].v});if(s.mix)o.mix=s.mix.components.map(function(c){return {component:c.name,share_pct:c.share_pct,licence:c.lic||null}});return o}),
    sources:{card:'/#/recipe-card/'+D.model.slug,config_json:D.arch.config_url}};
  return {name:name,preset:P,train:T,rec:rec,diff:diff,miss:miss,cmd:'python -m elbowgrease.train --preset '+name+' --run runs/'+name+' --tokens '+(tk?tk.toExponential(3).replace('e+','e'):'?')+' --bs '+bs+' --accum '+acc+(seq?' --ctx '+seq:'')+' --adam_lr '+T.adam_lr+' --device cuda --obs'};
}
function yaml(o,ind){
  ind=ind||'';var out='';
  if(Array.isArray(o)){o.forEach(function(x){if(x&&typeof x==='object'){var s=yaml(x,ind+'  ').replace(/^\s+/,'');out+=ind+'- '+s}else out+=ind+'- '+sc(x)+'\n'});return out}
  Object.keys(o).forEach(function(k){var v=o[k];if(v&&typeof v==='object'){out+=ind+k+':'+((Array.isArray(v)&&!v.length)?' []\n':'\n'+yaml(v,ind+'  '))}else out+=ind+k+': '+sc(v)+'\n'});return out}
function sc(v){if(v==null)return 'null';if(typeof v==='number'||typeof v==='boolean')return String(v);var s=String(v);return /^[\w./+-]+$/.test(s)&&!/^(true|false|null|\d)/i.test(s)?s:JSON.stringify(s)}
function pyPreset(E){var P=E.preset;return '# add to PRESETS in elbowgrease/elbowgrease/model.py\n"'+E.name+'": Config('+Object.keys(P).map(function(k){return k+'='+(P[k]==null?'None':P[k])}).join(', ')+'),\n'}
function exportSec(D){
  var E=ebConfig(D);
  var h='<h3 class="h3">Export as elbowgrease config</h3><p class="sx">elbowgrease (../elbowgrease, <code>model.py</code> <code>Config</code> + <code>train.py</code> arguments) has no config-file loader: the preset goes into <code>PRESETS</code>, the arguments onto the command line. The export carries both, the reference recipe for comparison, and every difference the elbowgrease model cannot express.</p>';
  h+='<div style="display:flex;gap:8px;flex-wrap:wrap;margin:8px 0"><button class="btn" data-x="json">⬇ JSON</button><button class="btn" data-x="yaml">⬇ YAML</button><button class="btn" data-x="py">⬇ Python preset</button></div>';
  h+='<div class="rc-pre" id="rc-pre"></div>';
  h+='<h3 class="h3 sec">Not expressible in elbowgrease, or unknown</h3><ul>'+E.diff.map(function(x){return '<li>'+esc(x)+'</li>'}).join('')+E.miss.map(function(x){return '<li>'+unk()+' '+esc(x)+'</li>'}).join('')+'</ul>';
  return {html:h,E:E};
}
function doc(E,D){return {format:'elbowgrease-preset/1',generated_by:'zoo #/recipe-card/'+D.model.slug,reference:{slug:D.model.slug,name:D.model.name,hf_id:D.model.hf_id},preset_name:E.name,preset:E.preset,train:E.train,command:E.cmd,reference_recipe:E.rec,differences:E.diff,unknown:E.miss}}
function dl(name,text,type){try{var a=document.createElement('a');a.href=URL.createObjectURL(new Blob([text],{type:type||'text/plain'}));a.download=name;document.body.appendChild(a);a.click();setTimeout(function(){URL.revokeObjectURL(a.href);a.remove()},500)}catch(e){}}

function render(el,arg,Q){
  Q=Q||{};var only=Q.only?String(Q.only).split(','):null;function on(k){return !only||only.indexOf(k)>=0}
  var slug=arg||'smollm2-360m';
  return Promise.all([fetch('api/recipe-cards').then(function(r){return r.json()}),fetch('api/recipe-card?slug='+encodeURIComponent(slug)).then(function(r){return r.json().then(function(j){if(!r.ok)throw new Error(j.error||('HTTP '+r.status));return j})})]).then(function(a){
    var L=a[0],D=a[1],m=D.model;
    var h=CSS+'<section class="panel detail"><h2>Recipe card: '+esc(m.name)+'</h2><p class="sx">Everything needed to reproduce this model. Each value links to its source (paper section, model card, config.json); <span class="rc-unk">⚠ unknown</span> marks a gap, <span class="rc-unk chk">⚠ not published</span> a value we checked for and the authors did not release; ƒ = computed from other rows.</p>';
    h+='<div style="display:flex;gap:12px;align-items:center;flex-wrap:wrap;margin:8px 0"><label style="font-size:12px;color:var(--mute)">Model <select id="rc-sel" aria-label="model">'+L.map(function(x){return '<option value="'+esc(x.slug)+'"'+(x.slug===m.slug?' selected':'')+'>'+esc(x.name||x.slug)+(x.params_total?' ('+Z.fmt.params(x.params_total)+')':'')+'</option>'}).join('')+'</select></label>'+openChip(m)+
      '<a href="'+esc(Z.link('model',m.slug+'/ov'))+'">model page</a>'+(m.card_url?'<a href="'+esc(m.card_url)+'" target="_blank" rel="noopener">↗ model card</a>':'')+'<a href="'+esc(Z.link('recipe')+'?models='+m.slug)+'">recipe compare</a>'+(m.license_tag?'<span class="vchip">'+esc(m.license_tag)+'</span>':'')+'</div>';
    h+=tiles(D)+(on('arch')?archSec(D):'')+(on('tok')?tokSec(D):'')+(on('stages')?stageSec(D):'')+(on('calc')?calcSec(D):'');
    var X=exportSec(D);if(on('export'))h+=X.html;h+='</section>';
    el.innerHTML=h;
    el.querySelector('#rc-sel').onchange=function(e){location.hash=Z.link('recipe-card',e.target.value)};
    ['peak','mfu','win','micro','ckpt'].forEach(function(k){var n=el.querySelector('#rc-'+k);if(n)n.oninput=n.onchange=function(){drawEst(D,el)}});if(el.querySelector('#rc-est'))drawEst(D,el);
    var E=X.E,pre=el.querySelector('#rc-pre'),cur='json';if(!pre)return;
    function show(w){cur=w;pre.textContent=w==='json'?JSON.stringify(doc(E,D),null,2):w==='yaml'?yaml(doc(E,D)):pyPreset(E)+'\n# '+E.cmd+'\n'}
    show('json');
    Array.prototype.forEach.call(el.querySelectorAll('button[data-x]'),function(b){b.onclick=function(){var w=b.getAttribute('data-x');show(w);dl(E.name+(w==='json'?'.json':w==='yaml'?'.yaml':'.py'),pre.textContent,w==='json'?'application/json':'text/plain')}});
  }).catch(function(e){el.innerHTML=CSS+'<section class="panel detail"><div class="empty">Could not load the recipe card: '+esc(e.message)+'</div></section>'});
}
Z.view('recipe-card',{title:'Recipe card',nav:false,group:'datasets',render:function(el,arg,params){el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';return render(el,arg,params)}});
})();
