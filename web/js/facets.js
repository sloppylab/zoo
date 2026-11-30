/* facets.js: generic model facets. One registry of filterable fields, shared by the Models list (filtering, chips) and every view that
   shows a value (links). Loaded after core.js, before the views.
   URL grammar: #/models?f.<field>=<value>  (AND across fields; inside a field "a,b" = OR for categories)
     categorical  f.attn=MLA            f.attn=MLA,GQA          (case-insensitive)
     numeric      f.params=5B..13B      f.ctx=1000000..         f.experts=896        f.active=..3B     (K M B T suffixes; lo.. = at least, ..hi = at most)
     date         f.rel=2026-09         f.rel=2026-06..2026-12
     relation     f.dataset=<id|name|hf id>   f.bench=<name> [f.min=<score>]
   Path style (#/models/f.arch=moe) is accepted as an alias of the query style. Legacy values keep their meaning: f.ctx=128000 = at least, f.active=3 = at most 3B,
   f.lic=osi|restricted|noncommercial = license kind (any other value = license tag), f.size=lt1b|1-10b|10-40b|40-150b|gt150b. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,F=Z.facet={};
var DS={};F.setDatasets=function(d){DS=d||{}};
function P(m,k){var r=null;for(var i=0;i<m.params.length;i++){var p=m.params[i];if(p.key===k){if(!p.stage)return p.val;if(r==null)r=p.val}}return r}
function num(v){return typeof v==='number'&&isFinite(v)?v:(typeof v==='string'&&v.trim()!==''&&isFinite(+v)?+v:null)}
function maxL(m,k){var v=null;m.layers.forEach(function(l){if(l[k]!=null&&(v==null||l[k]>v))v=l[k]});return v}
function uniq(a){var s={},o=[];a.forEach(function(x){if(x!=null&&x!==''&&!s[x]){s[x]=1;o.push(x)}});return o}
function short(o){return o?o.split(/[(\/,]/)[0].trim():null}
var SIZES=[['lt1b','<1B',0,1e9],['1-10b','1-10B',1e9,1e10],['10-40b','10-40B',1e10,4e10],['40-150b','40-150B',4e10,1.5e11],['gt150b','>150B',1.5e11,1e99]];
F.SIZES=SIZES;
function fmtN(x){if(x==null)return '?';if(x>=1e12)return +(x/1e12).toPrecision(3)+'T';if(x>=1e9)return +(x/1e9).toPrecision(3)+'B';if(x>=1e6)return +(x/1e6).toPrecision(3)+'M';if(x>=1e3)return +(x/1e3).toPrecision(3)+'K';return String(+x.toPrecision(4))}
function fmtCtx(x){return x>=1e6?+(x/1e6).toPrecision(3)+'M':x>=1e3?+(x/1e3).toPrecision(3)+'K':String(x)}
function fmtB(x){return Z.fmt.bytes(x)}

/* Engram (n-gram hash lookup memory): any lookup_ or engram config key or lookup_table/engram breakdown component */
function jl(v){if(Array.isArray(v))return v;if(typeof v==='string'&&v.charAt(0)==='['){try{return JSON.parse(v)}catch(e){}}return v==null?[]:[v]}
function eng(m){
  if(m._eng)return m._eng;
  var e={has:false},ks=m.params.filter(function(p){return /^(lookup_|engram)/.test(p.key)}),bs=m.brk.filter(function(b){return /^(lookup_table|engram)/.test(b.component)});
  e.has=ks.length>0||bs.length>0||m.brk.some(function(b){return b.component==='lookup_proj'});
  function n1(k){var a=jl(P(m,k)).map(num).filter(function(x){return x!=null});return a.length?a[0]:null}
  e.layers=jl(P(m,'lookup_table_layers')).map(num).filter(function(x){return x!=null});
  e.ngram=n1('lookup_max_ngram');e.heads=n1('lookup_heads');e.hash=n1('lookup_hash_vocab');e.dim=n1('lookup_table_dim');e.cvocab=n1('lookup_compressed_vocab');
  var t=0;bs.forEach(function(b){t+=b.params_logical||0});e.tbl=t||null;e.share=t&&m.ptot?t/m.ptot*100:null;
  m._eng=e;return e;
}
F.eng=eng;
/* ---------- derived features (cached per model object) ---------- */
/* Qwen2/2.5 and similar configs carry sliding_window but use_sliding_window=false: the window is not used */
function swOff(m){var u=P(m,'use_sliding_window');return u!=null&&/^(0|false)$/i.test(String(u))}
function feat(m){
  if(m._ft)return m._ft;
  var f={},fa=m.facts||{};
  var nh=num(P(m,'num_attention_heads')),kv=num(P(m,'num_key_value_heads')),hd=num(P(m,'head_dim')),hid=num(P(m,'hidden_size'));
  var at=[];
  if(P(m,'kv_lora_rank')!=null)at.push('MLA');
  else if(kv!=null&&nh!=null){at.push(kv===1?'MQA':kv<nh?'GQA':'MHA')}
  var lt=String(P(m,'layer_types')||'');
  if(m.layers.some(function(l){return l.attention_scope==='sliding'})||/sliding/.test(lt)||(num(P(m,'sliding_window'))>0&&!swOff(m)))at.push('sliding window');
  if(m.layers.some(function(l){return l.block_type==='linear_attn'})||P(m,'linear_key_head_dim')!=null||/linear_attention/.test(lt))at.push('linear hybrid');
  if(P(m,'sparse_attn_topk')!=null||/sparse_attention/.test(lt))at.push('sparse attention');
  if(P(m,'kv_compress_ratios')!=null)at.push('KV compression');
  var cf=m.cfg||{},mty=String((m.facts||{}).model_type||''),ev={};
  function has(k){return cf[k]!=null&&cf[k]!==''}
  function tru(k){var v=cf[k];return v===true||v===1||(typeof v==='string'&&/^(true|1|yes)$/i.test(v))}
  var ssmCfg=has('hybrid_override_pattern')?/M/.test(String(cf.hybrid_override_pattern)):has('layers_block_type')?/mamba/.test(JSON.stringify(cf.layers_block_type)):(has('mamba_d_state')||has('mamba_n_heads')||has('mamba_num_heads')||has('ssm_state_size'))&&!(lt&&!/mamba|ssm/.test(lt));
  if(m.layers.some(function(l){return l.block_type==='ssm'||l.block_type==='mamba'})||/mamba|ssm/.test(lt)||ssmCfg){at.push('SSM');ev['attn/SSM']=ssmCfg&&!/mamba|ssm/.test(lt)?'config: mamba/ssm keys or layer pattern':'config: layer types'}
  /* Gated DeltaNet: the Qwen3-Next linear-attention schema (linear_key_head_dim + linear_num_value_heads, layer_types with linear_attention) or a known GDN model type */
  if((P(m,'linear_key_head_dim')!=null&&P(m,'linear_num_value_heads')!=null)){at.push('Gated DeltaNet');ev['attn/Gated DeltaNet']='config: linear_key_head_dim + linear_num_value_heads (Qwen3-Next schema)'}
  else if(/^olmo_hybrid/.test(mty)){at.push('Gated DeltaNet');ev['attn/Gated DeltaNet']='inferred from model type '+mty}
  if(eng(m).has)at.push('Engram');
  f.attn=at;
  f.block=uniq(m.layers.map(function(l){return l.block_type==='attention'&&l.attention_scope==='sliding'?'sliding attention':l.block_type}));
  var pos=[],rs=String(P(m,'rope_scaling')||'');
  if(P(m,'rope_theta')!=null||P(m,'qk_rope_head_dim')!=null||P(m,'partial_rotary_factor')!=null||P(m,'mrope_section')!=null)pos.push('RoPE');
  if(P(m,'mrope_section')!=null)pos.push('M-RoPE');
  if(/yarn|beta_fast/i.test(rs))pos.push('YaRN');else if(/high_freq_factor|llama3/i.test(rs))pos.push('Llama3 scaling');else if(/longrope|su\b|short_factor/i.test(rs))pos.push('LongRoPE');else if(/dynamic|linear/i.test(rs))pos.push('RoPE scaling');
  var prf=num(P(m,'partial_rotary_factor'));if(prf!=null&&prf<1)pos.push('partial RoPE');
  /* NoPE (layers without a position signal): explicit no_rope_layers with a 0, a no_rope/nope layer interval, position_embedding_type=nope, MLA with mla_use_nope; else known model types */
  var nrl=cf.no_rope_layers,nopeWhy=null;
  if(Array.isArray(nrl)&&nrl.some(function(x){return x===0||x===false}))nopeWhy='config: no_rope_layers';
  else if(num(cf.no_rope_layer_interval)>0||num(cf.nope_layer_interval)>0)nopeWhy='config: no_rope_layer_interval';
  else if(/^nope$/i.test(String(cf.position_embedding_type||cf.positional_embedding_type||'')))nopeWhy='config: position_embedding_type=nope';
  else if(tru('mla_use_nope')||tru('full_nope'))nopeWhy='config: mla_use_nope / full_nope';
  else if(/^(llama4|cohere2|nemotron_h)/.test(mty))nopeWhy='inferred from model type '+mty;
  if(nopeWhy){pos.push('NoPE');ev['pos/NoPE']=nopeWhy}
  var abw=null;
  if(tru('alibi')||/^alibi$/i.test(String(cf.position_embedding_type||cf.positional_embedding_type||'')))abw='config: alibi / position_embedding_type';
  else if(/^(bloom|mpt)/.test(mty))abw='inferred from model type '+mty;
  if(abw){pos.push('ALiBi');ev['pos/ALiBi']=abw}
  f.pos=pos;
  /* QK-norm: explicit config switch, else known model types whose modelling code always normalises q and k */
  var qkWhy=null,qkKeys=['use_qk_norm','qk_norm','qk_layernorm','apply_qk_norm','normalize_qk_projections'];
  qkKeys.forEach(function(k){if(!qkWhy&&tru(k))qkWhy='config: '+k});
  if(!qkWhy&&has('qk_norm_type')&&!/^(none|false)$/i.test(String(cf.qk_norm_type)))qkWhy='config: qk_norm_type='+cf.qk_norm_type;
  if(!qkWhy&&/^(qwen[3-9]|olmo2|olmo3|olmoe|olmo_hybrid|gemma3|gemma4)/.test(mty))qkWhy='inferred from model type '+mty;
  f.qknorm=qkWhy?['yes']:[];if(qkWhy)ev['qknorm/yes']=qkWhy;
  /* normalisation kind: explicit rms_norm_eps / layer_norm_eps, else known model types */
  var nk=null,nw=null;
  if(has('rms_norm_eps')){nk='RMSNorm';nw='config: rms_norm_eps'}
  else if(/rms/i.test(String(cf.normalization_layer_name||cf.norm_type||''))){nk='RMSNorm';nw='config: normalization_layer_name / norm_type'}
  else if(/^(nemotron_h|lfm2|olmoe|olmo2|olmo3)/.test(mty)){nk='RMSNorm';nw='inferred from model type '+mty}
  else if(has('layer_norm_eps')||has('layer_norm_epsilon')){nk='LayerNorm';nw='config: layer_norm_eps'}
  else if(/layer_?norm/i.test(String(cf.norm_type||''))){nk='LayerNorm';nw='config: norm_type='+cf.norm_type}
  else if(has('layer_norm_type')||has('do_layer_norm_before')){nk='LayerNorm';nw='config: '+(has('layer_norm_type')?'layer_norm_type':'do_layer_norm_before')}
  else if(/^(olmo|opt|gpt2|gpt_neox)/.test(mty)){nk='LayerNorm';nw='inferred from model type '+mty}
  f.norm=nk?[nk]:[];if(nk)ev['norm/'+nk]=nw;
  f.ev=ev;
  var prec=[];['weights_dtype'].forEach(function(k){var v=P(m,k);if(v)prec.push(String(v))});
  m.arts.forEach(function(a){if(a.dtype)prec.push(a.dtype);if(a.quant_method)prec.push(a.quant_method)});
  if(P(m,'quant_method'))prec.push(String(P(m,'quant_method')));if(P(m,'expert_dtype'))prec.push(String(P(m,'expert_dtype')));
  f.prec=uniq(prec);
  f.ffn=uniq(m.layers.map(function(l){return l.ffn_type}));
  var ex=maxL(m,'experts');if(ex==null||ex<2)ex=num(P(m,'num_experts'));
  f.experts=ex!=null&&ex>1?ex:null;
  var tk=maxL(m,'topk');f.topk=tk!=null?tk:num(P(m,'num_experts_per_tok'));
  f.shared=num(P(m,'num_shared_experts'));
  var nl=m.layers.reduce(function(a,l){return a+(l.n||0)},0)||num(P(m,'num_layers'));f.layers=nl||null;
  f.kvheads=kv;f.heads=nh;f.headdim=hd!=null?hd:(hid&&nh?Math.round(hid/nh):null);f.hidden=hid;
  f.vocab=num(P(m,'vocab_size'));f.kvbytes=num(P(m,'kv_cache_bytes_per_token'));f.window=maxL(m,'win')||(swOff(m)?null:num(P(m,'sliding_window')))||null;
  f.mtp=num(P(m,'num_nextn_predict_layers'));
  f.tie=P(m,'tie_word_embeddings')==null?[]:[num(P(m,'tie_word_embeddings'))?'tied':'untied'];
  f.act=P(m,'activation')?[String(P(m,'activation'))]:[];
  f.router=P(m,'router_scoring')?[String(P(m,'router_scoring'))]:[];
  var tok=null;m.comp.forEach(function(c){if(c.training_tokens&&(tok==null||c.training_tokens>tok))tok=c.training_tokens});f.tokens=tok;
  var fl=null;m.comp.forEach(function(c){if(c.compute_flop&&(fl==null||c.compute_flop>fl))fl=c.compute_flop});f.flop=fl;
  var moe=fa.is_moe===1||(f.experts!=null);
  f.moe=fa.is_moe===0&&f.experts==null?['no']:moe?['yes']:(m.ptot&&m.active&&m.active<m.ptot*.9?['yes']:[]);
  var ar=null;if(fa.architecture_class==='hybrid')ar='hybrid';else if(fa.is_moe===1)ar='moe';else if(fa.is_moe===0)ar='dense';else if(m.ptot&&m.active)ar=m.active<m.ptot*.9?'moe':'dense';
  f.arch=ar?[ar]:[];
  m._ft=f;return f;
}
F.feat=feat;

/* ---------- field registry ---------- */
/* cat: get -> array of strings.  num: get -> number, fmt, bucket(v)->[lo,hi]|null (null = exact), mode for plain value: 'eq'|'ge'|'le'. */
var R=F.fields={};
function cat(k,label,get,o){R[k]=Object.assign({k:k,label:label,kind:'cat',get:get},o||{})}
function numf(k,label,get,fmt,o){R[k]=Object.assign({k:k,label:label,kind:'num',get:get,fmt:fmt||fmtN,plain:'eq'},o||{})}
function arr(v){return v==null||v===''?[]:[String(v)]}
var COMPL={lookup_table:'Engram lookup table',lookup_proj:'Engram projection'};
var ARCHL={moe:'MoE',dense:'Dense',hybrid:'Hybrid'};
/* size / total */
numf('params','Total params',function(m){return m.ptot},fmtN,{bucket:function(v){return [v/1.6,v*1.6]}});
numf('active','Active params',function(m){return m.active},fmtN,{plain:'le',unit:1e9,bucket:function(v){return [v/1.6,v*1.6]}});
cat('size','Size class',function(m){var p=m.ptot;if(p==null)return [];var z=SIZES.filter(function(x){return p>=x[2]&&p<x[3]})[0];return z?[z[0]]:[]},{vlabel:function(v){var z=SIZES.filter(function(x){return x[0]===v})[0];return z?z[1]:v}});
/* openness component status: f.comp=weights:open  (component:status, status = open|partial|closed|unknown|na) */
cat('comp','Openness component',function(m){return Object.keys(m.items||{}).map(function(k){return k+':'+m.items[k].s})},{vlabel:function(v){return String(v).replace(/_/g,' ').replace(':',' = ')}});
cat('arch','Architecture',function(m){return feat(m).arch},{vlabel:function(v){return ARCHL[v]||v}});
cat('moe','MoE',function(m){return feat(m).moe},{vlabel:function(v){return v==='yes'?'MoE':'dense (not MoE)'}});
numf('layers','Layers',function(m){return feat(m).layers});
numf('hidden','Hidden size',function(m){return feat(m).hidden});
/* attention */
cat('attn','Attention',function(m){return feat(m).attn});
cat('block','Block type',function(m){return feat(m).block},{vlabel:Z.lab});
numf('heads','Attention heads',function(m){return feat(m).heads});
numf('kvheads','KV heads',function(m){return feat(m).kvheads});
numf('headdim','Head dim',function(m){return feat(m).headdim});
numf('window','Sliding window',function(m){return feat(m).window},fmtCtx,{plain:'ge'});
cat('engram','Engram (n-gram lookup memory)',function(m){return [eng(m).has?'yes':'no']},{vlabel:function(v){return v==='yes'?'has Engram':'no Engram'}});
cat('englayer','Engram layers',function(m){return eng(m).layers.map(String)},{vlabel:function(v){return 'layer '+v}});
numf('engngram','Engram max n-gram',function(m){return eng(m).ngram});
numf('engheads','Engram heads',function(m){return eng(m).heads});
numf('enghash','Engram hash vocab',function(m){return eng(m).hash},fmtN,{bucket:function(v){return [v*.9,v*1.1]}});
numf('engdim','Engram table dim',function(m){return eng(m).dim});
numf('engcvocab','Engram compressed vocab',function(m){return eng(m).cvocab},fmtN,{bucket:function(v){return [v*.9,v*1.1]}});
numf('engparams','Engram lookup-table params',function(m){return eng(m).tbl},fmtN,{bucket:function(v){return [v/1.6,v*1.6]}});
numf('engshare','Engram share of total params',function(m){return eng(m).share},function(x){return (+x.toPrecision(3))+'%'},{bucket:function(v){return [v*.75,v*1.25]}});
/* MoE */
numf('experts','Routed experts',function(m){return feat(m).experts});
numf('topk','Experts per token',function(m){return feat(m).topk});
numf('shared','Shared experts',function(m){return feat(m).shared});
cat('router','Router scoring',function(m){return feat(m).router},{vlabel:Z.lab});
cat('ffn','FFN type',function(m){return feat(m).ffn});
cat('act','Activation',function(m){return feat(m).act},{vlabel:Z.lab});
/* context, position, memory */
numf('ctx','Context',function(m){return m.ctx},fmtCtx,{plain:'ge',bucket:function(v){var T=[4000,8000,16000,32000,64000,128000,200000,256000,512000,1000000,2000000,10000000],lo=null;T.forEach(function(t){if(t<=v*1.0001)lo=t});return lo==null?[v,null]:[lo,null]}});
cat('qknorm','QK-norm',function(m){return feat(m).qknorm},{vlabel:function(v){return v==='yes'?'QK-norm':v}});
cat('norm','Normalisation',function(m){return feat(m).norm});
cat('pos','Position encoding',function(m){return feat(m).pos});
numf('kvbytes','KV cache / token',function(m){return feat(m).kvbytes},fmtB,{bucket:function(v){return v===0?null:[v/1.5,v*1.5]}});
numf('mtp','MTP layers',function(m){return feat(m).mtp});
/* tokenizer, embeddings, precision */
numf('vocab','Vocabulary',function(m){return feat(m).vocab},function(x){return x.toLocaleString('en-US')},{bucket:function(v){return [v*.9,v*1.1]}});
cat('tie','Embeddings',function(m){return feat(m).tie});
cat('prec','Precision',function(m){return feat(m).prec});
/* training */
numf('tokens','Training tokens',function(m){return feat(m).tokens},fmtN,{bucket:function(v){return [v/1.6,v*1.6]}});
numf('flop','Training compute',function(m){return feat(m).flop},function(x){return Z.sciText(x,1)+' FLOP'},{html:function(x){return Z.sci(x,1)+' FLOP'},bucket:function(v){return [v/2,v*2]}});
numf('share','Active share',function(m){return m.ptot&&m.active?m.active/m.ptot*100:null},function(x){return (+x.toPrecision(3))+'%'},{bucket:function(v){return [v*.75,v*1.25]}});
numf('ckpt','Checkpoint size',function(m){var t=0;m.arts.forEach(function(a){t+=a.total_size_bytes||0});return t||null},function(x){return fmtN(x)+'B'},{bucket:function(v){return [v/1.5,v*1.5]}});
numf('shards','Shards',function(m){var t=0;m.arts.forEach(function(a){t+=a.shard_count||0});return t||null});
numf('tpp','Tokens per active param',function(m){var t=feat(m).tokens,a=m.active||m.ptot;return t&&a?t/a:null},function(x){return String(Math.round(x))},{bucket:function(v){return [v/1.5,v*1.5]}});
numf('stages','Training stages',function(m){return m.stages.length||null});
numf('embshare','Embedding + LM head share',function(m){var t=0,e=0;m.brk.forEach(function(b){t+=b.params_logical||0;if(b.component==='embed_in'||b.component==='lm_head')e+=b.params_logical||0});return t&&e?e/t*100:null},function(x){return (+x.toPrecision(3))+'%'},{bucket:function(v){return [v*.75,v*1.25]}});
cat('wfmt','Weight format',function(m){return uniq(m.arts.map(function(a){return a.format}))});
cat('comp','Parameter component',function(m){return uniq(m.brk.map(function(b){return b.component}))},{vlabel:function(v){return COMPL[v]||Z.lab(v)}});
F.compLabel=function(v){return COMPL[v]||Z.lab(v)};
/* identity, license, openness */
cat('cls','Openness',function(m){return arr(m.cls)},{vlabel:function(v){return (Z.CLS[v]||[v])[0]}});
cat('access','Access',function(m){return arr(m.access)},{vlabel:Z.lab});
cat('lic','License',function(m){return uniq([m.lic,m.lic_kind])},{note:'license tag or kind'});
cat('lick','License kind',function(m){return arr(m.lic_kind)},{vlabel:function(v){return {osi:'OSI license',restricted:'restricted / custom',noncommercial:'non-commercial'}[v]||v}});
cat('org','Organization',function(m){return arr(short(m.org))},{startsWith:true});
cat('class','Architecture class',function(m){return arr((m.facts||{}).architecture_class)},{vlabel:Z.lab});
cat('paradigm','Paradigm',function(m){return arr((m.facts||{}).paradigm)},{vlabel:Z.lab});
cat('mtype','Model type',function(m){return arr((m.facts||{}).model_type)},{vlabel:Z.lab});
cat('mm','Multimodal',function(m){var v=(m.facts||{}).is_multimodal;return v==null?[]:[v?'yes':'no']},{vlabel:function(v){return v==='yes'?'multimodal':'text only'}});
numf('rel','Released',function(m){return null},function(x){return x},{kind:'date'});
R.rel.kind='date';R.rel.getS=function(m){return m.rel||null};
/* relations */
R.dataset={k:'dataset',label:'Trained on',kind:'rel'};
R.bench={k:'bench',label:'Has result on',kind:'rel'};
R.indep={k:'indep',label:'Independent results',kind:'rel'};
/* legacy field names */
var ALIASES={};F.alias=ALIASES;

/* generic: any model_params key. f.p.<key>=<value> (string/bool/number exact, or lo..hi) */
function pdef(k){return typeof k==='string'&&k.indexOf('p.')===0?{k:k,key:k.slice(2),label:Z.keyLabel(k.slice(2)).t,kind:'param'}:null}
function dget(k){return R[k]||pdef(k)}
F.paramMatch=function(m,key,raw){
  var l=String(raw).toLowerCase(),i=l.indexOf('..'),lo=null,hi=null,x=null;
  if(i>=0){lo=l.slice(0,i)===''?null:parseN(l.slice(0,i));hi=l.slice(i+2)===''?null:parseN(l.slice(i+2))}
  else if(/^-?[0-9.]+(e[+-]?\d+)?$/.test(l))x=parseFloat(l);
  return m.params.some(function(p){if(p.key!==key)return false;var v=p.val;
    if(i>=0){var n=num(v);return n!=null&&(lo==null||isNaN(lo)||n>=lo)&&(hi==null||isNaN(hi)||n<=hi)}
    if(x!=null){var n2=num(v);if(n2!=null)return Math.abs(n2-x)<=1e-9*Math.max(1,Math.abs(x))}
    return String(v).toLowerCase()===l})};
/* ---------- parsing ---------- */
function parseN(s,unit){s=String(s).trim();var mm=/^([0-9]*\.?[0-9]+(?:e[+-]?\d+)?)\s*([kKmMbBtT]?)$/.exec(s);if(!mm)return NaN;var x=parseFloat(mm[1]),u={'':unit||1,k:1e3,K:1e3,m:1e6,M:1e6,b:1e9,B:1e9,t:1e12,T:1e12}[mm[2]];return x*u}
/* numeric raw -> {lo,hi} (null = open) or null if unparsable */
F.range=function(def,raw){
  raw=String(raw);var i=raw.indexOf('..');
  if(i>=0){var a=raw.slice(0,i),b=raw.slice(i+2);var lo=a===''?null:parseN(a,def.unit),hi=b===''?null:parseN(b,def.unit);if((lo!=null&&isNaN(lo))||(hi!=null&&isNaN(hi)))return null;return {lo:lo,hi:hi}}
  var v=parseN(raw,def.unit);if(isNaN(v))return null;
  if(!/[a-zA-Z]$/.test(raw)||def.plain==='eq'){}
  return def.plain==='ge'?{lo:v,hi:null}:def.plain==='le'?{lo:null,hi:v}:{lo:v,hi:v};
};
function pad2(s){return s}
F.vals=function(raw){return String(raw).split(',').map(function(s){return s.trim()}).filter(Boolean)};

/* does model m satisfy f.<k>=raw ; ctx has {min} for bench */
F.match=function(m,k,raw,ctx){
  var d=dget(k);if(!d||raw==null||raw==='')return true;
  if(d.kind==='param')return F.paramMatch(m,d.key,raw);
  if(d.kind==='cat'){
    var have=d.get(m).map(function(x){return String(x).toLowerCase()});
    return F.vals(raw).some(function(v){v=v.toLowerCase();return have.some(function(h){return d.startsWith?h.indexOf(v)===0:h===v})});
  }
  if(d.kind==='num'){var r=F.range(d,raw);if(!r)return true;var x=d.get(m);if(x==null)return false;
    return (r.lo==null||x>=r.lo*(r.lo===r.hi?.9999:1))&&(r.hi==null||x<=r.hi*(r.lo===r.hi?1.0001:1))}
  if(d.kind==='date'){var s=m.rel;if(!s)return false;var i=raw.indexOf('..');if(i<0)return s.indexOf(raw)===0;var a=raw.slice(0,i),b=raw.slice(i+2);return (a===''||s.slice(0,a.length)>=a)&&(b===''||s.slice(0,b.length)<=b)}
  if(k==='dataset'){var q=dsSplit(raw),ids=dsIds(q.id);return m.ds.some(function(x){if(!ids[x.dataset_id])return false;return q.role==='any'||(q.role?x.role===q.role:(x.role!=='eval'&&x.role!=='referenced'))})}
  if(k==='bench'){var l=raw.toLowerCase(),mn=ctx&&ctx.min!==''&&ctx.min!=null&&!isNaN(+ctx.min)?+ctx.min:null,best=null;m.evals.forEach(function(e){if(e.v!=null&&e.bench.toLowerCase()===l&&(best==null||e.v>best))best=e.v});return best!=null&&(mn==null||best>=mn)}
  if(k==='indep'){return m.evals.some(function(e){return e.kind!=='self_reported'})}
  return true;
};
/* f.dataset=<id|name|hf id>[:role]  role = any | eval | referenced | pretrain | sft ...; default = trained on (not eval/referenced) */
function dsSplit(raw){var i=raw.lastIndexOf(':'),r=i>0?raw.slice(i+1):'';if(i>0&&/^(any|eval|referenced|pretrain|midtrain|anneal|sft|preference|rl)$/.test(r))return {id:raw.slice(0,i),role:r};return {id:raw,role:''}}
var dsCache={};
function dsIds(raw){
  var key=raw.toLowerCase();if(dsCache[key]&&dsCache.d===DS)return dsCache[key];if(dsCache.d!==DS){dsCache={d:DS}}
  var o={};Object.keys(DS).forEach(function(id){var x=DS[id];if(String(x.id)===raw||(x.name||'').toLowerCase()===key||(x.hf_id||'').toLowerCase()===key)o[x.id]=1});
  if(!Object.keys(o).length)Object.keys(DS).forEach(function(id){var x=DS[id];if(((x.name||'')+' '+(x.hf_id||'')).toLowerCase().indexOf(key)>=0)o[x.id]=1});
  return dsCache[key]=o}
F.datasetName=function(raw){var ids=Object.keys(dsIds(raw));return ids.length?DS[ids[0]].name:raw};

/* ---------- labels ---------- */
F.valueLabel=function(k,raw){
  var d=dget(k);if(!d)return raw;
  if(d.kind==='param')return String(raw);
  if(d.kind==='cat')return F.vals(raw).map(function(v){return d.vlabel?d.vlabel(v):v}).join(' or ');
  if(d.kind==='num'){var r=F.range(d,raw);if(!r)return raw;
    if(r.lo!=null&&r.hi!=null)return r.lo===r.hi?d.fmt(r.lo):d.fmt(r.lo)+' – '+d.fmt(r.hi);
    return r.lo!=null?'≥ '+d.fmt(r.lo):'≤ '+d.fmt(r.hi)}
  if(d.kind==='date'){var i=raw.indexOf('..');return i<0?raw:(raw.slice(0,i)||'…')+' – '+(raw.slice(i+2)||'now')}
  if(k==='dataset'){var q=dsSplit(raw);return (/^\d+$/.test(q.id)?F.datasetName(q.id):q.id)+(q.role==='any'?' (any role)':q.role?' ('+q.role+')':'')}
  if(k==='indep')return 'yes';
  return raw;
};
F.label=function(k){var d=dget(k);return d?d.label:k};
F.known=function(k){return !!dget(k)};

/* ---------- links ---------- */
/* raw filter string for a value: cat -> the value, num -> bucket around it (or exact), date -> month */
F.raw=function(k,v){
  var d=dget(k);if(!d)return String(v);
  if(d.kind==='param')return typeof v==='object'?JSON.stringify(v):String(v);
  if(d.kind==='num'&&typeof v==='number'){
    if(d.bucket){var b=d.bucket(v);if(b){var f=function(x){if(x==null)return '';var s=x>=1e12?x/1e12:x>=1e9?x/1e9:x>=1e6?x/1e6:x>=1e3?x/1e3:x,u=x>=1e12?'T':x>=1e9?'B':x>=1e6?'M':x>=1e3?'K':'';var y=+s.toPrecision(2);return (x>=1e3?y:+x.toPrecision(3))+u};
      if(k==='flop'||k==='kvbytes')f=function(x){return x==null?'':String(+x.toPrecision(2))};
      if(k==='ctx')f=function(x){return x==null?'':String(x)};
      return f(b[0])+'..'+f(b[1])}}
    return String(v)+'..'+String(v)}
  if(d.kind==='date')return String(v).slice(0,7);
  return String(v);
};
/* current filters from the hash (only in the models / model views): used so a click inside the list ANDs with what is already filtered */
function currentF(){
  var c=Z.params(),o={};if(c.view!=='models'&&c.view!=='model')return o;
  Object.keys(c.params).forEach(function(k){if(k.indexOf('f.')===0&&k!=='f.fresh')o[k]=c.params[k]});return o}
F.href=function(k,v,opts){
  opts=opts||{};var p=opts.merge===false?{}:currentF();
  p['f.'+k]=opts.raw||F.raw(k,v);
  if(k==='bench'&&opts.min!=null)p['f.min']=opts.min;
  return Z.link('models','',p)};
/* html: a subtle link to the list filtered by field=value. text defaults to the value. */
F.a=function(k,v,text,opts){
  if(v==null||v==='')return text==null?'':esc(text);
  var d=dget(k),ht=!(opts&&opts.html)&&d&&d.html&&text==null&&typeof v==='number',t=text!=null?text:(d&&d.kind==='num'&&typeof v==='number'?(ht?d.html(v):d.fmt(v)):d&&d.vlabel?d.vlabel(String(v)):String(v)),raw_=(opts&&opts.html)||ht;
  if(F.featOk&&F.featOk(k,v)&&(typeof v!=='number'||k.indexOf('p.')===0))return '<a class="fl" href="'+esc(Z.featLink(k,v))+'" title="About this feature">'+(raw_?t:esc(t))+'</a>'+F.featSide(k,v,opts);
  var tip=(opts&&opts.title)||'Show models with '+F.label(k).toLowerCase()+': '+F.valueLabel(k,F.raw(k,v));
  var nf=F.numFeat&&F.numFeat[k]&&typeof v==='number'&&v>0?' <a class="fl ff" href="'+esc(Z.featLink(k,'yes'))+'" title="About '+esc(F.numFeat[k])+' (paper, code, adoption)">'+esc(F.numFeat[k])+'</a>':'';
  return '<a class="fl" href="'+esc(F.href(k,v,opts))+'" title="'+esc(tip)+'">'+(raw_?t:esc(t))+'</a>'+nf};
/* category chip(s): a link styled as a small pill */
F.chip=function(k,v,text,opts){
  if(v==null||v==='')return '';var d=dget(k),t=text!=null?text:(d&&d.vlabel?d.vlabel(String(v)):String(v));
  if(F.featOk&&F.featOk(k,v))return '<a class="fl vchip" href="'+esc(Z.featLink(k,v))+'" title="'+esc('About '+t+' (paper, code, models)')+'">'+esc(t)+'</a>'+F.featSide(k,v,opts);
  return '<a class="fl vchip" href="'+esc(F.href(k,v,opts))+'" title="'+esc('Show models with '+F.label(k).toLowerCase()+': '+t)+'">'+esc(t)+'</a>'};
F.chips=function(k,vs,opts){return (vs||[]).map(function(v){return F.chip(k,v,null,opts)}).join('')};

/* ---------- filters from params ---------- */
F.pa=function(key,v,text,chip){return (chip?F.chip:F.a)('p.'+key,v,text)};
F.fromParams=function(P){var o={};Object.keys(P).forEach(function(k){if(k.indexOf('f.')===0&&k!=='f.fresh'&&k!=='f.min'&&P[k]!=='')o[k.slice(2)]=P[k]});return o};
})();

/* ---------- feature pages (#/feature/<facet>/<value>, see views/feature.js) ---------- */
/* Z.featLink(facet,value): route link of the feature page. Chips and values of these facets open it; a small second link keeps "filter the models list". */
(function(){
var Z=window.Z,F=Z.facet,esc=Z.esc;
F.featKeys={attn:1,pos:1,qknorm:1,norm:1,router:1,act:1,prec:1,tie:1,ffn:1,block:1,engram:1,moe:1,arch:1,class:1,paradigm:1,wfmt:1,'p.load_balancing':1,'p.attn_output_gate':1};
Z.featLink=function(facet,value){if(facet==='p.attn_output_gate'&&/^(1|true|yes)$/i.test(String(value)))value='true';return Z.link('feature',[facet,String(value)])};
/* numeric facets whose value links to the filtered list; the small label after it opens the feature page <facet>/yes */
F.numFeat={mtp:'MTP',shared:'shared experts'};
F.featOk=function(k,v){return !!F.featKeys[k]&&v!=null&&v!==''&&String(v).indexOf(',')<0&&typeof v!=='object'};
F.featSide=function(k,v,opts){return ' <a class="fl ff" href="'+esc(F.href(k,v,opts))+'" title="Filter the models list by this value">≡</a>'};
var st=document.createElement('style');st.textContent='a.ff{font-size:10px;color:var(--mute);margin-left:2px;text-decoration:none}a.ff:hover{text-decoration:underline}';document.head.appendChild(st);
})();
