/* core.js: the Z namespace (see web/README.md). Loaded first. Owns routing, data cache, helpers, nav, compare tray, live poll, ingest. */
(function(){
'use strict';
var Z=window.Z=window.Z||{};
var $=function(s,r){return (r||document).querySelector(s)};
Z.$=$;

/* ---------- helpers ---------- */
Z.esc=function(s){return s==null?'':String(s).replace(/[&<>"]/g,function(c){return{'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]})};
var esc=Z.esc;
var TODAY=new Date();
Z.ageM=function(d){if(!d)return null;var t=new Date(d+'T00:00:00Z');return (TODAY-t)/2629800000};
Z.fmt={
  /* generic number; digits optional (default: integer if whole, else 1 decimal) */
  num:function(x,d){if(x==null||isNaN(x))return '—';return d==null?(Math.abs(x-Math.round(x))<1e-9?String(Math.round(x)):(+x).toFixed(1)):(+x).toFixed(d)},
  /* 1.2B, 15T, 340M, 8.0K: used for params, tokens, counts */
  params:function(n){if(n==null)return'—';var u=[[1e12,'T'],[1e9,'B'],[1e6,'M'],[1e3,'K']];for(var i=0;i<u.length;i++)if(n>=u[i][0])return String(+(n/u[i][0]).toPrecision(3))+u[i][1];return String(n)},
  pct:function(x,d){return x==null||isNaN(x)?'—':(+x).toFixed(d==null?1:d)+'%'},
  date:function(s){return s?String(s).slice(0,10):''},
  ago:function(d){var a=Z.ageM(d);if(a==null)return '';if(a<1)return Math.max(0,Math.round(a*30.4))+' d ago';if(a<24)return Math.round(a)+' mo ago';return (a/12).toFixed(1)+' yr ago'}
};
Z.fmt.tokens=Z.fmt.params;
/* signed one-decimal number, used by divergence tables */
Z.f1=function(x){return x==null?'—':(+x).toFixed(1)};
/* signed one-decimal number with a real minus sign: +7.3, −0.6 */
Z.fs=function(x){if(x==null)return '—';var a=Math.abs(x).toFixed(1);return (a==='0.0'?'':x>0?'+':'−')+a};
/* value or a grey dash (html) */
Z.dash=function(v){return v==null||v===''?Z.na():esc(v)};
/* external <a>; (Z.link is the route link) */
Z.ext=function(u,t){return u?'<a href="'+esc(u)+'" target="_blank" rel="noopener">'+esc(t||u.replace(/^https?:\/\//,'').slice(0,50))+'</a>':''};
/* ---------- number formatting (shared) ---------- */
var SUPC={'0':'⁰','1':'¹','2':'²','3':'³','4':'⁴','5':'⁵','6':'⁶','7':'⁷','8':'⁸','9':'⁹','-':'⁻','−':'⁻','+':'⁺'};
Z.supText=function(n){return String(n).replace(/[-−+0-9]/g,function(c){return SUPC[c]})};
function sciParts(x,d){if(d==null){var m3=(+x).toExponential(2).split('e'),mm3=parseFloat(m3[0]);d=Number.isInteger(mm3)?0:(Number.isInteger(mm3*10)?1:2)}
  var s=(+x).toExponential(d).split('e');return {m:s[0],e:parseInt(s[1],10),d:d}}
/* scientific notation, html: 8.0 × 10<sup>24</sup>. d = mantissa decimals; omitted = as few as needed, and a mantissa of 1 is dropped (1e-20 -> 10<sup>−20</sup>) */
Z.sci=function(x,d){if(x==null||x===''||!isFinite(x))return '—';if(+x===0)return '0';var p=sciParts(Math.abs(x),d),mm=p.m==='1'&&d==null?'':p.m+' × ';
  return (x<0?'−':'')+mm+'10<sup>'+(p.e<0?'−':'')+Math.abs(p.e)+'</sup>'};
/* same, plain text with unicode superscripts (title attributes, chips, labels): 8.0 × 10²⁴ */
Z.sciText=function(x,d){if(x==null||x===''||!isFinite(x))return '—';if(+x===0)return '0';var p=sciParts(Math.abs(x),d),mm=p.m==='1'&&d==null?'':p.m+' × ';
  return (x<0?'−':'')+mm+'10'+Z.supText(p.e)};
/* html-escape text and turn 2.77e+24 style numbers inside it into 2.77 × 10<sup>24</sup> */
Z.sciIn=function(t){return esc(t).replace(/(\d+(?:\.\d+)?)e([+-]?\d+)\b/g,function(_,m,e){return m+' × 10<sup>'+(e<0?'−':'')+Math.abs(e)+'</sup>'})};
Z.group=function(n){return n==null||isNaN(n)?'—':(+n).toLocaleString('en-US')};
/* compact with 4 significant digits: 763205315794 -> 763.2B ; 27781427952 -> 27.78B */
Z.fmt.big=function(n){if(n==null||isNaN(n))return '—';var a=Math.abs(n),u=[[1e12,'T'],[1e9,'B'],[1e6,'M'],[1e3,'K']];
  for(var i=0;i<u.length;i++)if(a>=u[i][0])return String(+(n/u[i][0]).toPrecision(4))+u[i][1];return String(+(+n).toPrecision(4))};
/* big integer as html: compact text, exact value on hover */
Z.bigHtml=function(n){if(n==null)return '—';if(Math.abs(n)<1e5)return Z.group(n);return '<span title="'+esc(Z.group(n))+'">'+Z.fmt.big(n)+'</span>'};
/* bytes, binary units: 28672 -> 28 KiB */
Z.fmt.bytes=function(b){if(b==null||isNaN(b))return '—';var u=['B','KiB','MiB','GiB','TiB'],i=0,x=Math.abs(b);while(x>=1024&&i<u.length-1){x/=1024;i++}
  return (b<0?'-':'')+(i?String(+x.toPrecision(3)):String(Math.round(x)))+' '+u[i]};
/* "—" for a missing value, with the reason on hover */
Z.NA_TIP='not published / not recorded';
Z.na=function(){return '<span class="na" title="'+Z.NA_TIP+'">—</span>'};

/* ---------- human labels for raw identifiers ---------- */
/* raw id -> label; the raw id stays available as a tooltip (Z.labHtml). Fallback: underscores to spaces, first letter capital. */
Z.LABEL={
  encoder_decoder:'Encoder–decoder',decoder_only:'Decoder-only',encoder_only:'Encoder-only',
  open_weights:'Open weights',open_llm_leaderboard_v2:'Open LLM Leaderboard v2',open_llm_leaderboard_v1:'Open LLM Leaderboard v1',paper_tables:'paper tables',hf_eval_results:'HF eval results',model_card_readme:'model card README',api_only:'API only',closed:'Closed',
  moe:'Mixture of experts',dense:'Dense',hybrid:'Hybrid',
  qwen2:'Qwen2',qwen3:'Qwen3',qwen3_moe:'Qwen3 MoE',qwen3_5:'Qwen3.5',qwen3_next:'Qwen3-Next',llama:'Llama',gpt_neox:'GPT-NeoX',gpt2:'GPT-2',
  deepseek_v3:'DeepSeek V3',deepseek_v32:'DeepSeek V3.2',deepseek_v4:'DeepSeek V4',deepseek_v41:'DeepSeek V4.1',lfm2:'LFM2',mistral:'Mistral',mixtral:'Mixtral',gemma2:'Gemma 2',gemma3:'Gemma 3',
  sqrtsoftplus:'√softplus',sigmoid:'sigmoid',softmax:'softmax',noaux_tc:'aux-loss-free (noaux_tc)',
  silu:'SiLU',gelu:'GELU',relu:'ReLU',swiglu:'SwiGLU',
  dynamic:'dynamic',static:'static',
  linear_attn:'linear attention',embed_in:'input embeddings',lm_head:'output head (LM head)',dense_mlp:'dense MLP',routed_expert:'routed experts',shared_expert:'shared experts',
  fully_open:'Fully open',self_reported:'self-reported',independent:'independent',
  osi:'OSI license',restricted:'restricted / custom',noncommercial:'non-commercial',
  full_attention:'full attention',sliding_attention:'sliding attention',linear_attention:'linear attention',
  decode_tok_s_per_gpu:'Decode speed per GPU',tok_s_per_user:'Decode speed per user',joules_per_token:'Energy per token'};
var UP={moe:'MoE',mla:'MLA',gqa:'GQA',mqa:'MQA',mlp:'MLP',ffn:'FFN',kv:'KV',lm:'LM',mtp:'MTP',rope:'RoPE',ssm:'SSM',llm:'LLM',hf:'HF',gpu:'GPU',api:'API',osi:'OSI',url:'URL',id:'ID',ctx:'context',tok:'tokens'};
Z.lab=function(raw){if(raw==null||raw==='')return '';var s=String(raw);if(Z.LABEL[s]!=null)return Z.LABEL[s];if(Z.CLS&&Z.CLS[s])return Z.CLS[s][0];
  if(!/^[a-z0-9_]+$/.test(s)||(s.indexOf('_')<0&&!UP[s]))return s;var t=s.replace(/_/g,' ').split(' ').map(function(w){return UP[w]||w}).join(' ');return t.charAt(0).toUpperCase()+t.slice(1)};
/* section / group heading: label with a capital first letter */
Z.title=function(raw){var l=Z.lab(raw);return UP[String(raw)]?l:l.charAt(0).toUpperCase()+l.slice(1)};
/* html: label with the raw id as tooltip when they differ */
Z.labHtml=function(raw){if(raw==null||raw==='')return Z.na();var l=Z.lab(raw);return l===String(raw)?esc(l):'<span title="'+esc(raw)+'">'+esc(l)+'</span>'};
/* benchmark source ids -> readable names; raw id kept as tooltip (Z.srcHtml) */
Z.SRC={'paper_tables:competitor':'Paper tables (competitor rows)','paper_tables:own':'Paper tables (authors\' own rows)',paper_tables:'Paper tables','llm-stats':'LLM Stats (aggregator)',model_card_readme:'Model card README',epoch_benchmarks:'Epoch AI benchmarks',hf_eval_results:'HF eval results',artificialanalysis:'Artificial Analysis','terminal-bench-leaderboard':'Terminal-Bench leaderboard',livebench:'LiveBench',helm:'HELM','scale-labs-seal':'Scale SEAL',vals_ai:'Vals AI',matharena:'MathArena','swebench-leaderboard':'SWE-bench leaderboard',open_llm_leaderboard_v1:'Open LLM Leaderboard v1',open_llm_leaderboard_v2:'Open LLM Leaderboard v2'};
Z.srcLab=function(raw){if(raw==null||raw==='')return '';var s=String(raw);return Z.SRC[s]||s.replace(/_/g,' ')};
Z.srcHtml=function(raw){if(raw==null||raw==='')return Z.na();var l=Z.srcLab(raw);return l===String(raw)?esc(l):'<span title="'+esc(raw)+'">'+esc(l)+'</span>'};
/* one-line explainer under a section title */
Z.sx=function(t){return '<p class="sx">'+t+'</p>'};
/* a "lo-hi" range, or one value when they are equal at the shown precision */
Z.range=function(lo,hi){var a=Z.f1(lo),b=Z.f1(hi);return a===b?a:a+'–'+b};

/* config keys (model_params): readable name + what it is. Raw key is shown small next to it. [label, tooltip] */
Z.KEYS={
  attention_bias:['Attention projection bias','Whether the Q/K/V/O linear layers have bias terms'],
  head_dim:['Head dimension','Width of one attention head'],
  num_attention_heads:['Attention heads','Number of query heads'],
  num_key_value_heads:['KV heads','Number of key/value heads; fewer than query heads = grouped-query attention (GQA), 1 = multi-query (MQA)'],
  sliding_window:['Sliding-window size','Each token attends only to this many previous tokens in sliding-window layers'],
  hidden_size:['Hidden size','Width of the residual stream (d_model)'],
  layer_types:['Layer types','Per-layer attention kind (full / sliding / linear)'],
  max_position_embeddings:['Max positions (config)','Longest sequence the config declares; the usable context may differ'],
  num_layers:['Layers','Number of transformer blocks'],
  params_active_decode:['Active params, decode','Parameters touched per generated token'],
  params_active_draft:['Active params, draft','Parameters touched by the speculative-decoding draft head'],
  params_active_prefill:['Active params, prefill','Parameters touched per prompt token'],
  tie_word_embeddings:['Tied embeddings','Input embedding and output head share one weight matrix'],
  activation:['Activation function','Non-linearity in the feed-forward block'],
  intermediate_size:['FFN width','Hidden width of the dense feed-forward block'],
  kv_cache_bytes_per_token:['KV cache per token','Bytes of attention cache stored per token of context (computed from the config)'],
  norm_eps:['Norm epsilon','Small constant added inside RMSNorm / LayerNorm for numerical stability'],
  weights_dtype:['Weights dtype','Numeric format of the published weights'],
  initializer_range:['Init std-dev','Standard deviation of the weight initialisation'],
  vocab_size:['Vocabulary size','Number of tokens in the tokenizer'],
  num_experts:['Routed experts','Experts per MoE layer that the router chooses from'],
  num_experts_per_tok:['Experts per token','How many routed experts each token is sent to (top-k)'],
  num_shared_experts:['Shared experts','Experts every token always passes through'],
  quant_method:['Quantization method','Quantization scheme of the published weights'],
  kv_lora_rank:['KV latent rank (MLA)','Rank of the compressed KV latent in multi-head latent attention'],
  o_groups:['Output projection groups','Grouped output projection of attention'],
  q_lora_rank:['Query latent rank','Low-rank bottleneck of the query projection'],
  qk_rope_head_dim:['RoPE head dimension','Part of each Q/K head that carries rotary position information'],
  sparse_attn_indexer_head_dim:['Sparse indexer head dim','Head width of the lightweight indexer that picks tokens for sparse attention'],
  sparse_attn_indexer_heads:['Sparse indexer heads','Heads of the sparse-attention indexer'],
  sparse_attn_topk:['Sparse attention top-k','Tokens each query attends to under sparse attention'],
  lookup_hash_vocab:['Engram hash vocabulary','Hash slots of the n-gram lookup table'],
  lookup_max_ngram:['Engram max n-gram','Longest n-gram the lookup memory hashes'],
  lookup_table_layers:['Engram layers','Layers that read from the lookup memory'],
  num_nextn_predict_layers:['MTP layers','Multi-token-prediction layers (predict extra future tokens)'],
  residual_streams:['Residual streams','Parallel residual streams (hyper-connections)'],
  swiglu_limit:['SwiGLU clamp','Clamp applied to SwiGLU activations'],
  first_k_dense_layers:['Leading dense layers','First layers that use a dense FFN instead of MoE'],
  moe_intermediate_size:['Expert FFN width','Hidden width of one routed expert'],
  n_expert_groups:['Expert groups','Groups the experts are split into for group-limited routing'],
  norm_topk_prob:['Normalise top-k weights','Renormalise the selected experts’ routing weights to sum to 1'],
  routed_scaling_factor:['Routed scaling factor','Multiplier on the routed experts’ output'],
  topk_groups:['Groups selected','Expert groups kept per token in group-limited routing'],
  load_balancing:['Load balancing','How the router keeps experts evenly used (noaux_tc = auxiliary-loss-free balancing with a learned bias)'],
  moe_layer_frequency:['MoE layer frequency','Every n-th layer is MoE'],
  mrope_interleaved:['M-RoPE interleaved','Multimodal RoPE sections interleaved rather than concatenated'],
  mrope_section:['M-RoPE sections','Rotary dimensions split across (time, height, width)'],
  rope_theta:['RoPE base (theta)','Base frequency of rotary position embeddings; larger = longer wavelengths'],
  kv_compress_ratios:['KV compression ratios','Per-layer compression factor of the cached keys/values'],
  kv_shared_source_layers:['KV-sharing source layers','Layers whose KV cache other layers reuse'],
  o_lora_rank:['Output latent rank','Low-rank bottleneck of the attention output projection'],
  sparse_attn_block_size:['Sparse block size','Tokens per block in block-sparse attention'],
  sparse_attn_candidate_blocks:['Sparse candidate blocks','Blocks considered by the sparse-attention indexer'],
  sparse_attn_candidate_layer:['Sparse candidate layer','Layer at which sparse candidates are chosen'],
  sparse_attn_index_layers:['Sparse indexer layers','Layers that compute sparse-attention indices'],
  draft_block_size:['Draft block size','Tokens the draft head proposes per step'],
  draft_markov_rank:['Draft Markov rank','Rank of the draft head’s Markov correction'],
  draft_target_layers:['Draft target layers','Target-model layers the draft head reads from'],
  encoder_layers:['Encoder layers','Layers in the encoder stack'],
  lookup_compressed_vocab:['Engram compressed vocabulary','Vocabulary size after canonicalising tokens for n-gram hashing'],
  lookup_heads:['Engram heads','Hash heads per n-gram order'],
  lookup_table_dim:['Engram table dimension','Embedding width of the lookup table'],
  lookup_table_rows:['Engram table rows','Rows of the lookup table(s)'],
  residual_mixing_sinkhorn_iters:['Sinkhorn iterations','Iterations normalising the residual-stream mixing matrix'],
  kv_bytes_per_token_reported:['KV cache per token (reported)','KV bytes per token as stated by the vendor, not computed'],
  draft_experts:['Draft experts','Routed experts in the draft head'],
  draft_experts_per_tok:['Draft experts per token','Experts per token in the draft head'],
  router_scoring:['Router scoring','Function that turns router logits into expert scores'],
  compressed_kv_rope_theta:['RoPE base, compressed KV','RoPE base for the compressed-KV layers'],
  rope_scaling:['RoPE scaling','Context-extension scheme applied to the rotary embeddings (YaRN, LongRoPE, …)'],
  expert_dtype:['Expert weight dtype','Numeric format of the routed-expert weights'],
  quant_activation_scheme:['Activation quantization','Dynamic = scales computed at run time; static = fixed'],
  quant_block_size:['Quantization block size','Weights per shared scale factor'],
  quant_scale_format:['Quantization scale format','Numeric format of the block scales'],
  partial_rotary_factor:['Rotary fraction','Fraction of each head that gets rotary embeddings'],
  quant_format:['Quantization format','Low-precision number format of quantised weights'],
  attn_output_gate:['Attention output gate','Output of attention is multiplied by a learned gate'],
  full_attention_interval:['Full-attention interval','Every n-th layer is full attention, the others are linear / sliding'],
  mtp_dedicated_embeddings:['MTP dedicated embeddings','MTP layers have their own embedding table'],
  state_bytes_per_sequence:['Recurrent state per sequence','Fixed-size state bytes kept per sequence by linear-attention / SSM layers'],
  router_aux_loss_coef:['Router aux-loss weight','Weight of the load-balancing loss during training'],
  linear_conv_kernel:['Linear-attention conv kernel','Width of the short convolution in linear-attention layers'],
  linear_key_head_dim:['Linear-attn key head dim','Key head width in linear-attention layers'],
  linear_num_key_heads:['Linear-attn key heads','Key heads in linear-attention layers'],
  linear_num_value_heads:['Linear-attn value heads','Value heads in linear-attention layers'],
  linear_value_head_dim:['Linear-attn value head dim','Value head width in linear-attention layers'],
  ssm_state_dtype:['Recurrent state dtype','Numeric format of the SSM / linear-attention state'],
  attn_output_gate_type:['Attention gate type','Non-linearity of the attention output gate'],
  hash_routed_layers:['Hash-routed layers','Layers where experts are chosen by a fixed hash instead of a learned router']};
Z.BOOLKEYS={attention_bias:1,tie_word_embeddings:1,norm_topk_prob:1,mrope_interleaved:1,attn_output_gate:1,mtp_dedicated_embeddings:1,is_moe:1,is_multimodal:1,gated:1};
/* {t: readable name, tip, raw} for a config key */
/* the spec catalogue (seeds/spec_fields.csv via /api/spec-fields): Z.SPEC[key] = {label, group, ord, unit, type, description, ...}, Z.SPECG = groups in order */
Z.SPEC={};Z.SPECG=[];
Z.setSpec=function(s){if(!s)return;Z.SPECG=s.groups.slice().sort(function(a,b){return a.ord-b.ord});Z.SPEC={};s.fields.forEach(function(f){Z.SPEC[f.key]=f})};
Z.keyLabel=function(k){var d=Z.KEYS[k],s=Z.SPEC[k];return {t:d?d[0]:s&&s.label?s.label:Z.lab(k),tip:d?d[1]:s?s.description||'':'',raw:k}};
/* readable key (html) with the raw config key small beneath */
Z.keyHtml=function(k){var d=Z.keyLabel(k);return '<span class="kn"'+(d.tip?' title="'+esc(d.tip)+'"':'')+'>'+esc(d.t)+'</span>'+(d.t!==k?' <code class="rk">'+esc(k)+'</code>':'')};

/* generic value of a config key / fact: {text (plain), html, raw}. Handles 0/1 flags, big ints, arrays, tiny floats, JSON, enums, units. */
function isPow10(x){if(!(x>0))return false;var e=Math.round(Math.log10(x));return Math.abs(x/Math.pow(10,e)-1)<1e-12}
function numFmt(v,unit,inArr){
  if(unit==='bytes'&&!inArr){var b=Z.fmt.bytes(v);return {text:b,html:'<span title="'+esc(Z.group(v)+' bytes')+'">'+esc(b)+'</span>'}}
  var a=Math.abs(v);
  if(a!==0&&a<1e-3)return {text:Z.sciText(v),html:Z.sci(v)};
  if(Math.round(v)===v){
    if(a>=1e5&&isPow10(a)&&!inArr&&unit!=='tokens')return {text:Z.sciText(v),html:Z.sci(v)};
    if(a>=1e7&&!inArr)return {text:Z.fmt.big(v),html:Z.bigHtml(v),exact:Z.group(v)};
    return {text:Z.group(v),html:Z.group(v)}}
  var s=String(+(+v).toPrecision(6));return {text:s,html:s}}
Z.val=function(v,key,unit){
  if(v==null||v==='')return null;
  if(typeof v==='boolean')return {text:v?'yes':'no',html:v?'yes':'no',raw:v};
  if(Z.BOOLKEYS[key]&&(v===0||v===1))return {text:v?'yes':'no',html:v?'yes':'no',raw:v};
  if(typeof v==='string'&&/^[\[{]/.test(v)){try{v=JSON.parse(v)}catch(e){
    var tk=(v.match(/"[^"]+"/g)||[]).slice(0,3).map(function(x){return Z.lab(x.slice(1,-1))});
    if(tk.length&&v.length>40){var t4=tk.join(' · ')+' … (list cut short in the registry)';return {text:t4,html:esc(t4),title:v,raw:v,long:true}}}}
  if(Array.isArray(v)&&v.length>6&&v.every(function(x){return typeof x==='string'})){var c={},o=[];v.forEach(function(x){if(!c[x]){c[x]=0;o.push(x)}c[x]++});
    if(o.length<=6){var t3=v.length+' entries: '+o.map(function(x){return c[x]+' × '+Z.lab(x)}).join(' · ');return {text:t3,html:esc(t3),title:v.join(', '),raw:v,long:true}}}
  if(Array.isArray(v)){var n=v.length,cut=n>12,sh=cut?v.slice(0,6).concat(['…'],v.slice(-2)):v;
    var parts=sh.map(function(x){return typeof x==='number'?numFmt(x,unit,true):{text:String(x),html:esc(String(x))}});
    var t=parts.map(function(p){return p.text}).join(' · ')+(cut?' ('+n+' items)':'');
    return {text:t,html:esc(t),title:cut?JSON.stringify(v):'',raw:v,long:true}}
  if(v&&typeof v==='object'){var t2=Object.keys(v).map(function(k){var x=v[k];return k+': '+(Array.isArray(x)?(x.length>6?'['+x.length+' values]':JSON.stringify(x)):typeof x==='number'?numFmt(x,null,true).text:String(x))}).join(' · ');
    return {text:t2,html:esc(t2),title:JSON.stringify(v),raw:v,long:true}}
  if(typeof v==='number'){var r=numFmt(v,unit,false);return {text:r.text,html:r.html,exact:r.exact,raw:v}}
  var l=Z.lab(v);return {text:l,html:Z.labHtml(v),raw:v,enum:l!==String(v)}};
Z.STAT_LABEL={open:'open',partial:'partial',closed:'closed',unknown:'unchecked',na:'n/a'};
Z.pill=function(s){return '<span class="pill p-'+s+'">'+Z.STAT_LABEL[s]+'</span>'};
Z.tbl=function(head,rows,empty){if(!rows.length)return '<div class="empty">'+esc(empty||'Nothing recorded.')+'</div>';return '<div class="tw"><table><thead><tr>'+head.map(function(x){return x.charAt(0)==='>'?'<th class="r">'+x.slice(1)+'</th>':'<th>'+x+'</th>'}).join('')+'</tr></thead><tbody>'+rows.join('')+'</tbody></table></div>'};
Z.CLS={fully_open:['Fully open','p-open','Weights, training data, code and recipe all public (true OSS)'],
 open_science:['Open science','p-partial','Weights plus substantial data and code public, but not every part'],
 open_weights_permissive:['Open weights · permissive','p-unknown','Weights under an OSI license (Apache-2.0, MIT, …); data and code closed or not audited'],
 open_weights_restricted:['Open weights · restricted','p-na','Weights downloadable; commercial use allowed under a custom license or usage rules (Llama, Gemma, Qwen license, OpenRAIL, NVIDIA Open Model)'],
 open_weights_noncommercial:['Open weights · non-commercial','p-closed','Weights downloadable for research / non-commercial use only (CC-BY-NC, ResearchRAIL)'],
 open_weights_unknown_license:['Open weights · license ?','p-na','Weights public; license not determined yet'],
 proprietary:['Proprietary','p-closed','API only; weights not released']};
Z.cls=function(m){var c=Z.CLS[m.cls]||['Unclassified','p-na',''];return {k:m.cls,t:c[0],c:c[1],d:c[2]}};
Z.verdict=function(m){
  if(m.access==='api_only'||m.access==='closed')return{k:'api',t:'not applicable (API only)',c:'p-closed'};
  if(!m.audited)return{k:'na',t:'not audited',c:'p-na'};
  if(m.verdict===1)return{k:'yes',t:'fully open',c:'p-open'};
  if(m.verdict===0)return{k:'no',t:'not fully open',c:'p-closed'};
  return{k:'und',t:'undecided (one check missing)',c:'p-partial'};
};
Z.CAUSE={same_protocol:'same protocol: real disagreement',effort_mismatch:'different reasoning effort',harness_or_scaffold:'different harness / agent scaffold',vendor_vs_independent:'vendor vs independent run',unknown:'unknown',identical_copy:'identical (copied)'};
/* one divergence table row (benchmark, lowest, highest, spread, vendor gap, cause) with a tooltip of every source */
Z.divRow=function(d){var f1=Z.f1;var t=Object.keys(d.detail).map(function(k){var x=d.detail[k];return Z.srcLab(k)+(Z.srcLab(k)!==k?' ('+k+')':'')+': '+f1(x.pct)+(x.effort?' ('+x.effort+')':'')+(x.harness?' ['+x.harness+']':'')}).join('\n');
  var bl=Z.link('bench',d.bench);
  return '<tr title="'+esc(t)+'"><td><a href="'+esc(bl)+'">'+esc(d.bench)+'</a>'+(d.subset?' <small>'+esc(d.subset)+'</small>':'')+'</td><td class="num">'+f1(d.lo)+' <small>'+Z.srcHtml(d.lo_src)+'</small></td><td class="num">'+f1(d.hi)+' <small>'+Z.srcHtml(d.hi_src)+'</small></td><td class="num"><b>'+f1(d.spread)+'</b></td><td class="num">'+(d.gap!=null?Z.fs(d.gap):'—')+'</td><td>'+esc(Z.CAUSE[d.cause]||d.cause)+'</td></tr>'};
/* data-pipeline step list of a dataset (html) */
Z.pipeHtml=function(x){var num=Z.fmt.params;
  return '<div class="pipe">'+x.pipe.map(function(p,i){var cnt=[];if(p.docs_in!=null||p.docs_out!=null)cnt.push('docs '+num(p.docs_in)+' → '+num(p.docs_out));if(p.tokens_in!=null||p.tokens_out!=null)cnt.push('tokens '+num(p.tokens_in)+' → '+num(p.tokens_out));
    return '<div class="step"><div class="dot"><b>'+p.o+'</b>'+(i<x.pipe.length-1?'<i></i>':'')+'</div><div class="body"><b>'+esc(p.t.replace(/_/g,' '))+'</b>'+(p.tool?' <span class="mono">'+esc(p.tool)+'</span>':'')+(cnt.length?'<div class="mono" style="color:var(--mute)">'+cnt.join(' · ')+'</div>':'')+(p.params?'<div class="mono" style="color:var(--mute);overflow-wrap:anywhere">'+esc(p.params)+'</div>':'')+(p.notes?'<div style="color:var(--mute)">'+esc(p.notes)+'</div>':'')+(p.url?'<div>'+Z.ext(p.url)+'</div>':'')+'</div></div>'}).join('')+'</div>'};

/* tiny DOM builder: Z.h('div',{class:'x',onclick:fn},'text',node,...) */
Z.h=function(tag,attrs){var e=document.createElement(tag);
  if(attrs)Object.keys(attrs).forEach(function(k){var v=attrs[k];if(v==null||v===false)return;if(k.slice(0,2)==='on'&&typeof v==='function')e.addEventListener(k.slice(2),v);else if(k==='html')e.innerHTML=v;else if(k==='class')e.className=v;else e.setAttribute(k,v===true?'':v)});
  for(var i=2;i<arguments.length;i++){(function add(c){if(c==null||c===false)return;if(Array.isArray(c))return c.forEach(add);e.appendChild(c.nodeType?c:document.createTextNode(String(c)))})(arguments[i])}
  return e};

/* ---------- eval provenance ---------- */
/* score with a provenance tooltip: source, url, kind, tier, harness, shots, effort */
Z.prov=function(ev){
  if(!ev)return '—';
  var s=ev.v!=null?(+ev.v).toFixed(1):ev.raw!=null?(+ev.raw).toFixed(0):'—';
  var t=[ev.src&&('source: '+ev.src),ev.kind&&('kind: '+ev.kind),ev.tier&&('tier: '+ev.tier),ev.harness&&('harness: '+ev.harness),ev.shot!=null&&ev.shot!==''&&('shots: '+ev.shot),ev.eff&&('effort: '+ev.eff),ev.url&&('url: '+ev.url),ev.mir&&'copy of another source'].filter(Boolean).join('\n');
  var h='<span class="prov" title="'+esc(t)+'">'+s+'</span>';
  return ev.url?'<a href="'+esc(ev.url)+'" target="_blank" rel="noopener" style="color:inherit;text-decoration:none">'+h+'</a>':h;
};
/* results are comparable only when effort, harness and shots match */
Z.comparable=function(a,b){var n=function(x){return x==null||x===''?'':String(x)};return !!a&&!!b&&n(a.eff)===n(b.eff)&&n(a.harness)===n(b.harness)&&n(a.shot)===n(b.shot)};

/* ---------- data ---------- */
var cache={};
function getJson(url){return fetch(url).then(function(r){if(!r.ok)throw new Error(url+': HTTP '+r.status);return r.json()})}
function once(k,fn){return cache[k]||(cache[k]=fn())}
Z.data={
  catalog:function(){return once('catalog',function(){return Promise.all([getJson('api/catalog'),getJson('api/spec-fields').catch(function(){return null})]).then(function(a){var c=a[0];Z.setSpec(a[1]);
    /* Dense models activate every parameter: fill active from total, flagged, so views can plot them on the active axis. */
    c.models.forEach(function(m){var moe=(m.facts&&m.facts.is_moe)||(m.layers||[]).some(function(l){return l.experts>1});
      if(m.active==null&&m.ptot&&!moe&&m.facts&&m.facts.is_moe===0){m.active=m.ptot;m.active_inferred=true}});
    c.models.sort(function(a,b){var o={yes:0,und:1,no:2,na:3,api:4};return o[Z.verdict(a).k]-o[Z.verdict(b).k]||(b.rel||'').localeCompare(a.rel||'')});return c})})},
  datasets:function(){return once('datasets',function(){return getJson('api/datasets')})},   /* object keyed by dataset id */
  divergence:function(){return once('divergence',function(){return getJson('api/divergence').catch(function(){return {items:[],bias:[],bench:[]}})})},
  external:function(){return once('external',function(){return getJson('api/external')})},
  hardware:function(){return once('hardware',function(){return getJson('api/hardware')})},
  /* the one serving calculation (zoo report fit via /api/fit); o = {gpu,gpus,ctx,batch,quant} */
  fit:function(slugs,o){var q='models='+encodeURIComponent(slugs.join(','))+'&gpu='+encodeURIComponent(o.gpu)+'&ctx='+(o.ctx||131072)+'&batch='+(o.batch||1)+(o.gpus?'&gpus='+o.gpus:'')+(o.quant?'&quant='+o.quant:'');return getJson('api/fit?'+q)},
  model:function(slug){return Z.data.catalog().then(function(c){return c.models.filter(function(m){return m.slug===slug})[0]})},
  modelById:function(id){return Z.data.catalog().then(function(c){return c.models.filter(function(m){return m.id==id})[0]})},
  invalidate:function(){cache={}}
};

/* ---------- compare picks ---------- */
Z.pick=(function(){
  var KEY='zoo.pick',MAX=6;
  function read(){try{var a=JSON.parse(localStorage.getItem(KEY)||'[]');return Array.isArray(a)?a.slice(0,MAX):[]}catch(e){return []}}
  function write(a){try{localStorage.setItem(KEY,JSON.stringify(a))}catch(e){}window.dispatchEvent(new CustomEvent('zoo:pick',{detail:a.slice()}))}
  return {max:MAX,
    list:function(){return read()},
    has:function(s){return read().indexOf(s)>=0},
    add:function(s){var a=read();if(a.indexOf(s)>=0)return true;if(a.length>=MAX)return false;a.push(s);write(a);return true},
    remove:function(s){var a=read().filter(function(x){return x!==s});write(a)},
    toggle:function(s){if(Z.pick.has(s)){Z.pick.remove(s);return false}return Z.pick.add(s)},
    clear:function(){write([])}};
})();

/* ---------- routing: #/<view>/<arg>[/<rest>]?k=v ---------- */
var views={},order=[],rendered={group:null,el:null};
var ALIAS={benches:'bench'};
var PLANNED=[['compare','Compare'],['frontier','Frontier'],['benches','Benchmarks'],['gpu','GPU fit']];
/* Z.view(name,{title,nav,render(el,arg,params,rest),group,keep}):
   group: nav highlight / shared pane (model -> 'models'); keep: re-render into the same element when the previous view had the same group (list+detail views). */
Z.view=function(name,o){o=o||{};o.name=name;o.group=o.group||name;if(!views[name])order.push(name);views[name]=o;if(booted)drawNav();return o};
Z.views=function(){return order.map(function(n){return views[n]})};
Z.renderModel=function(el){el.innerHTML='<div class="empty">Model view not loaded.</div>'};  /* replaced by model.js */

function seg(s){return encodeURIComponent(s).replace(/%2C/g,',')}
function qstr(p){var k=Object.keys(p||{}).filter(function(k){return p[k]!=null&&p[k]!==''});return k.length?'?'+k.map(function(x){return encodeURIComponent(x)+'='+encodeURIComponent(p[x]).replace(/%2C/g,',')}).join('&'):''}
Z.link=function(view,arg,params){var a=arg==null||arg===''?'':Array.isArray(arg)?'/'+arg.map(seg).join('/'):'/'+String(arg).split('/').map(seg).join('/');return '#/'+view+a+qstr(params)};
Z.go=function(view,arg,params){location.hash=Z.link(view,arg,params)};
function parse(){
  var h=location.hash.replace(/^#/,''),q='',i=h.indexOf('?');if(i>=0){q=h.slice(i+1);h=h.slice(0,i)}
  var parts=h.replace(/^\/+/,'').split('/').filter(function(x){return x!==''}).map(function(x){try{return decodeURIComponent(x)}catch(e){return x}});
  var p={};q.split('&').forEach(function(kv){if(!kv)return;var j=kv.indexOf('=');var k=j<0?kv:kv.slice(0,j),v=j<0?'':kv.slice(j+1);try{p[decodeURIComponent(k)]=decodeURIComponent(v.replace(/\+/g,' '))}catch(e){}});
  return {view:parts[0]||'',arg:parts[1]||'',rest:parts.slice(2).join('/'),params:p};
}
Z.params=function(){return parse()};
/* merge into the hash params without a history entry and without re-rendering; null/''/false removes a key */
Z.setParams=function(patch){var c=parse(),p=c.params;Object.keys(patch).forEach(function(k){var v=patch[k];if(v==null||v===''||v===false)delete p[k];else p[k]=v});
  var h=Z.link(c.view,[c.arg,c.rest].filter(Boolean).join('/'),p);if(h!==location.hash)history.replaceState(null,'',h)};

var LEGACY_VIEW={div:'divergence',coverage:'coverage',bar:'oss',ds:'datasets'};
/* old single-file hashes: #m<id>[:tab], #ds<id>, #ds, #div, #coverage, #bar */
function legacy(){
  var h=location.hash.replace(/^#/,'');
  if(h===''||h==='/'){location.replace('#/models');return true}
  if(h.charAt(0)==='/')return false;
  var mm=/^m(\d+)(?::(\w+))?$/.exec(h);
  if(mm){Z.data.modelById(mm[1]).then(function(m){location.replace(m?Z.link('model',m.slug+(mm[2]&&mm[2]!=='ov'?'/'+mm[2]:'')):'#/models')});return true}
  var dm=/^ds(\d+)$/.exec(h);if(dm){location.replace(Z.link('dataset',dm[1]));return true}
  if(LEGACY_VIEW[h]){location.replace('#/'+LEGACY_VIEW[h]);return true}
  location.replace('#/models');return true;
}
var seq=0;
function route(){
  if(legacy())return;
  var c=parse(),name=ALIAS[c.view]&&!views[c.view]?ALIAS[c.view]:c.view,v=views[name],main=$('#app');
  var n=++seq;
  drawNav(v?v.group:name);drawSub(v?v.group:null,name);
  if(!v){
    rendered={group:null,el:null};
    main.innerHTML='<div class="soonbox"><h2>'+esc(planTitle(c.view)||c.view||'View')+'</h2><p>Coming soon.</p><p><a href="#/models">Back to models</a></p></div>';stats();return}
  document.title=(v.title?v.title+' · ':'')+'Open Model Registry';
  var el;
  if(v.keep&&rendered.group===v.group&&rendered.el&&rendered.el.parentNode===main)el=rendered.el;
  else{el=document.createElement('div');el.className='pane';main.innerHTML='';main.appendChild(el)}   /* a fresh element per navigation: late async writes of an old view land in a detached node */
  rendered={group:v.group,el:el};
  Z.data.catalog().then(function(){if(n!==seq)return;return v.render(el,c.arg,c.params,c.rest)}).then(function(){stats()}).catch(function(e){if(n===seq&&el.parentNode)el.innerHTML='<div class="empty">Failed to load: '+esc(e.message)+'</div>';console.error(e)});
}
function planTitle(n){var r=PLANNED.filter(function(p){return p[0]===n})[0];return r&&r[1]}
Z.refresh=route;   /* re-render the current view */

/* ---------- shell: nav ---------- */
/* sub-tabs: one top tab per subject (group), its views as a second row */
var SUB={models:[['models','List'],['trends','Trends'],['adoption','Adoption'],['tokenizers','Tokenizers'],['archdiff','Arch diff'],['compare','Compare'],['frontier','Frontier'],['frontier-small','Frontier ≤2B'],['recipe-card','Recipe card'],['coverage','Coverage'],['sync','Sync']],
  datasets:[['datasets','List'],['dlabels','Labels'],['datarank','At equal compute'],['data','Ablation ranking'],['dcompare','Compare'],['recipe','Recipe compare'],['ablations','Ablations'],['lineage','Lineage'],['overlap','Overlap'],['contamination','Contamination'],['repeat','Repetition'],['mixes','Data mixes'],['mixing','Mix methods'],['synthetic','Synthetic ledger'],['mixtrends','Mix trends'],['steps','Pipeline steps']],
  benches:[['benches','Leaderboards'],['divergence','Source divergence']],
  papers:[['papers','List'],['new',"What's new"],['read','Read (pilot)'],['pipeline','Pipeline']]};
var SUBOF={tokenizer:'models',paper:'papers',model:'models',feature:'models',dataset:'datasets',ablation:'ablations',bench:'benches'};
function drawSub(group,name){
  var app=$('#app');if(!app)return;var s=$('#subnav');
  if(!s){s=document.createElement('nav');s.id='subnav';s.className='subnav';s.setAttribute('aria-label','Section');app.parentNode.insertBefore(s,app)}
  var L=SUB[group];if(!L){s.hidden=true;s.innerHTML='';return}
  var cur=SUBOF[name]||name;s.hidden=false;
  s.innerHTML=L.filter(function(x){return views[x[0]]}).map(function(x){return '<a href="'+Z.link(x[0])+'"'+(x[0]===cur?' aria-current="page"':'')+'>'+esc(x[1])+'</a>'}).join('');
}
var booted=false;
function drawNav(active){
  var nav=$('#nav');if(!nav)return;
  if(active===undefined)active=nav.dataset.active;nav.dataset.active=active||'';
  var items=order.map(function(n){return views[n]}).filter(function(v){return v.nav});
  PLANNED.forEach(function(p){if(views[p[0]]||views[ALIAS[p[0]]])return;if(!items.some(function(v){return v.name===p[0]||(ALIAS[p[0]]===v.name)}))items.push({name:p[0],title:p[1],group:p[0],soon:!views[ALIAS[p[0]]||p[0]]})});
  var TOP=['models','datasets','benches','papers','ideas','gpu','oss'];items.sort(function(x,y){var i=TOP.indexOf(x.name),j=TOP.indexOf(y.name);return (i<0?99:i)-(j<0?99:j)});
  var A=function(v){var B=BADGE[v.name];return '<a href="'+Z.link(v.name)+'"'+(v.soon?' class="soon"':'')+(v.group===active||v.name===active?' aria-current="page"':'')+(B?' title="'+esc(B[1])+'"':'')+'>'+esc(v.title||v.name)+(B?' <small class="nbadge">'+esc(B[0])+'</small>':'')+'</a>'};
  var MAIN=['models','datasets','benches','papers','ideas'],main=items.filter(function(v){return MAIN.indexOf(v.name)>=0}),more=items.filter(function(v){return MAIN.indexOf(v.name)<0});
  var inMore=more.some(function(v){return v.group===active||v.name===active});
  nav.innerHTML=main.map(A).join('')+(more.length?'<details class="more"'+(inMore?' data-on="1"':'')+'><summary>More</summary><div class="menu">'+more.map(A).join('')+'</div></details>':'');
  var d=nav.querySelector('details.more');if(d)d.onclick=function(e){if(e.target.closest('a'))d.open=false};
}
/* counts live in the nav tabs (badge + hover breakdown); one line instead of a separate stats row */
var BADGE={};
function kfmt(n){return n>=10000?(n/1000).toFixed(1).replace(/\.0$/,'')+'K':String(n)}
function stats(){
  Z.data.catalog().then(function(CAT){
    var M=CAT.models,c=CAT.counts,n=function(f){return M.filter(f).length};
    var A=n(function(m){return m.audited&&m.access!=='api_only'});
    BADGE={models:[String(M.length),M.length+' models: '+n(function(m){return m.cls==='fully_open'})+' fully open · '+n(function(m){return m.cls==='open_science'})+' open science · '+n(function(m){return (m.cls||'').indexOf('open_weights')===0})+' open weights only · '+n(function(m){return m.cls==='proprietary'})+' proprietary · '+A+' audited'],
      datasets:[String(c.datasets),c.datasets+' datasets · '+c.training_stages+' training stages · '+c.pipeline_steps+' pipeline steps · '+c.dataset_components+' components'],
      benches:[kfmt(c.eval_results),c.eval_results.toLocaleString('en-US')+' benchmark results'+(c.papers?' · '+c.papers+' papers':'')]};
    var st=$('#stats');if(st){st.innerHTML='';st.hidden=true}
    drawNav();
  }).catch(function(){});
}

/* ---------- compare tray (global) ---------- */
function tray(){
  var t=$('#tray');if(!t)return;var L=Z.pick.list();
  document.body.classList.toggle('has-tray',L.length>0);
  t.hidden=!L.length;
  t.innerHTML=L.length?'<div class="in"><span class="tt">Compare ('+L.length+'/'+Z.pick.max+')</span>'+L.map(function(s){return '<span class="tc"><span>'+esc(s)+'</span><button data-rm="'+esc(s)+'" aria-label="Remove '+esc(s)+' from compare" title="Remove">×</button></span>'}).join('')+'<button class="chip" id="trayclear">Clear</button><a class="go" href="'+Z.link('compare',L.join(','))+'">Open compare</a></div>':'';
  t.querySelectorAll('[data-rm]').forEach(function(b){b.onclick=function(){Z.pick.remove(b.dataset.rm)}});
  var cl=$('#trayclear');if(cl)cl.onclick=function(){Z.pick.clear()};
  document.querySelectorAll('.pickbtn[data-slug]').forEach(function(b){var on=L.indexOf(b.dataset.slug)>=0;b.setAttribute('aria-pressed',on);b.textContent=on?'✓ compare':'+ compare'});
}
/* html of the "+ compare" toggle for a model; clicks are handled by one delegated listener */
Z.pickBtn=function(slug){var on=Z.pick.has(slug);return '<button type="button" class="pickbtn" data-slug="'+esc(slug)+'" aria-pressed="'+on+'" title="Add to the compare tray (max '+Z.pick.max+')">'+(on?'✓ compare':'+ compare')+'</button>'};
document.addEventListener('click',function(e){var b=e.target.closest&&e.target.closest('.pickbtn[data-slug]');if(!b)return;e.preventDefault();e.stopPropagation();
  if(!Z.pick.toggle(b.dataset.slug))alert('Compare holds at most '+Z.pick.max+' models.')},true);
window.addEventListener('zoo:pick',tray);
window.addEventListener('storage',function(e){if(e.key==='zoo.pick')tray()});

/* ---------- live poll + ingest ---------- */
var lastV=null,stale=false;
/* new data never re-renders by itself (writers update the DB every few seconds); the dot becomes a refresh button */
function refreshNow(){stale=false;Z.data.invalidate();route();dot('ok','Connected, data current')}
/* status dot (no text): green = connected, the page reloads itself when the DB changes; red = server unreachable */
function dot(state,tip){var el=$('#live');if(!el)return;el.dataset.state=state;el.title=tip;el.textContent=state==='new'?'new data · refresh':'';el.style.cursor=state==='new'?'pointer':'';el.onclick=state==='new'?refreshNow:null}
Z.toast=function(msg,bad){var t=document.createElement('div');t.className='toast'+(bad?' bad':'');t.textContent=msg;document.body.appendChild(t);setTimeout(function(){t.remove()},5000)};
function poll(){fetch('api/version').then(function(r){return r.json()}).then(function(j){var v=JSON.stringify(j.v),now=new Date().toLocaleTimeString();
  if(lastV&&v!==lastV)stale=true;
  dot(stale?'new':'ok',stale?'The database changed since this page loaded: click to refresh (last check '+now+')':'Connected, data current (last check '+now+')');
  lastV=v}).catch(function(){dot('off','Server not reachable: data shown may be stale')})}
function boot(){
  booted=true;drawNav();tray();
  window.addEventListener('hashchange',route);
  $('#add').onclick=function(){$('#file').click()};
  $('#file').onchange=function(e){var f=e.target.files[0];if(!f)return;f.text().then(function(t){return fetch('api/ingest',{method:'POST',headers:{'Content-Type':'application/json'},body:t})}).then(function(r){return r.json()}).then(function(j){Z.toast(j.ok?'Loaded '+j.file:'Error: '+(j.error||j.log),!j.ok)}).catch(function(err){Z.toast('Error: '+err.message,true)});e.target.value=''};
  setInterval(poll,15000);poll();
  route();
}
if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',boot);else boot();
})();
