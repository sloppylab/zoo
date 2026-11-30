/* tokenizers.js: #/tokenizers (every tokenizer in the registry, grouped) and #/tokenizer/<id> (one tokenizer: spec, models sharing it, languages).
   Data: the tokenizer params of each model in the catalog (vocab_size, tokenizer_type/class, byte_fallback, special tokens, chat template ...), from HF tokenizer files and configs.
   Identity: models share a tokenizer when vocab size and tokenizer-file bytes are equal (id "<vocab>-<bytes>"; "<vocab>" alone when the file size is unknown). A strong heuristic, not a hash. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
function P(m,k){var r=null;for(var i=0;i<m.params.length;i++){var p=m.params[i];if(p.key===k){if(!p.stage)return p.val;if(r==null)r=p.val}}return r}
function tid(m){var v=P(m,'vocab_size');if(v==null)return null;var b=P(m,'tokenizer_files_bytes');return b!=null?v+'-'+b:String(v)}
var cache=null,cacheFor=null;
function groups(cat){
  if(cache&&cacheFor===cat)return cache;
  var g={};cat.models.forEach(function(m){var id=m.params&&m.params.length?tid(m):null;if(!id)return;(g[id]=g[id]||{id:id,ms:[]}).ms.push(m)});
  var L=Object.keys(g).map(function(k){var t=g[k];t.ms.sort(function(a,b){return (a.rel||'9').localeCompare(b.rel||'9')});
    var f=t.ms[0];t.vocab=P(f,'vocab_size');t.first=f;
    function pick(k2){var c={};t.ms.forEach(function(m){var v=P(m,k2);if(v!=null&&v!=='')c[v]=(c[v]||0)+1});var ks=Object.keys(c).sort(function(a,b){return c[b]-c[a]});return ks.length?ks[0]:null}
    t.type=pick('tokenizer_type');t.cls=pick('tokenizer_class');t.bf=pick('byte_fallback');t.sp=pick('special_tokens_count');t.added=pick('added_tokens_count');
    t.chat=pick('chat_template_style');t.bytes=pick('tokenizer_files_bytes');
    t.orgs={};t.ms.forEach(function(m){if(m.org)t.orgs[m.org]=(t.orgs[m.org]||0)+1});
    t.name=(f.name||f.slug).replace(/[-_ ](instruct|base|chat|it|\d+(\.\d+)?[bm]).*$/i,'')||f.name;
    return t});
  L.sort(function(a,b){return b.ms.length-a.ms.length||b.vocab-a.vocab});cacheFor=cat;return cache=L}
Z.tokenizerId=tid;
function bf(v){return v==null?'·':(+v?'yes':'no')}
function vlink(v){return v==null?'·':'<a href="'+esc(Z.link('models','',{'f.vocab':v}))+'" title="Models with this vocabulary size">'+Z.group(+v)+'</a>'}
function tlink(t){return '<a href="'+esc(Z.link('tokenizer',t.id))+'">'+esc(t.name)+' <small style="color:var(--mute)">'+Z.group(t.vocab)+'</small></a>'}
function chip(on,href,t){return '<a class="chip" href="'+esc(href)+'" aria-pressed="'+on+'" style="text-decoration:none">'+t+'</a>'}
function list(el,cat,params){
  var L=groups(cat),type=params.type||'',q=(params.q||'').toLowerCase(),types={};
  L.forEach(function(t){var k=t.type||'unknown';types[k]=(types[k]||0)+1});
  var R=L.filter(function(t){return (!type||(t.type||'unknown')===type)&&(!q||(t.name+' '+t.cls+' '+t.ms.map(function(m){return m.slug}).join(' ')).toLowerCase().indexOf(q)>=0)});
  var nm=L.reduce(function(a,t){return a+t.ms.length},0),sh=L.filter(function(t){return t.ms.length>1}).length;
  var h='<div class="dh"><div><h2>Tokenizers <small style="font-weight:400;color:var(--mute)">vocabulary, type, special tokens and who shares them</small></h2><div class="sub"><span>'+L.length+' distinct tokenizers</span><span>'+nm+' models</span><span>'+sh+' shared by 2+ models</span></div></div></div>';
  h+='<section class="panel" style="margin-top:10px"><div class="chips"><b style="font-size:12px;align-self:center;width:70px">Type</b>'+chip(!type,Z.link('tokenizers','',{q:params.q}),'All')+
    Object.keys(types).sort(function(a,b){return types[b]-types[a]}).map(function(k){return chip(type===k,Z.link('tokenizers','',{type:k,q:params.q}),esc(k)+' <small>'+types[k]+'</small>')}).join('')+'</div></section>';
  h+='<section class="panel" style="margin-top:10px"><div class="tw"><table style="font-size:12.5px"><thead><tr><th>Tokenizer</th><th class="r">Vocabulary</th><th>Type</th><th>Class</th><th>Byte fallback</th><th class="r">Special tokens</th><th>Chat template</th><th class="r">Models</th><th>First seen</th><th>Organizations</th></tr></thead><tbody>'+
    R.map(function(t){var os=Object.keys(t.orgs).sort(function(a,b){return t.orgs[b]-t.orgs[a]});
      return '<tr><td>'+tlink(t)+'</td><td class="num">'+vlink(t.vocab)+'</td><td>'+(t.type?'<a href="'+esc(Z.link('tokenizers','',{type:t.type}))+'">'+esc(t.type)+'</a>':'·')+'</td><td><small>'+esc(t.cls||'·')+'</small></td><td>'+bf(t.bf)+'</td><td class="num">'+(t.sp==null?'·':Z.group(+t.sp))+'</td><td><small>'+esc(t.chat||'·')+'</small></td>'+
        '<td class="num"><a href="'+esc(Z.link('tokenizer',t.id))+'">'+t.ms.length+'</a></td><td><a href="'+esc(Z.link('model',t.first.slug))+'" title="'+esc(t.first.slug)+'">'+esc(t.first.slug.length>26?t.first.slug.slice(0,25)+'…':t.first.slug)+'</a><br><small>'+esc(t.first.rel||'')+'</small></td><td><small>'+os.slice(0,3).map(esc).join(', ')+(os.length>3?' +'+(os.length-3):'')+'</small></td></tr>'}).join('')+'</tbody></table></div>'+
    '<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">Models share a tokenizer when vocabulary size and tokenizer-file size are equal (heuristic). Values come from each model\'s tokenizer files and configs on Hugging Face; models without them are not listed. Click a vocabulary size for all models with it.</p></section>';
  el.innerHTML=h}
function one(el,cat,id){
  var L=groups(cat),t=L.filter(function(x){return x.id===id})[0];
  if(!t){el.innerHTML='<div class="empty">No tokenizer <b>'+esc(id)+'</b>. <a href="'+Z.link('tokenizers')+'">All tokenizers</a></div>';return}
  var f=t.first,keys=['vocab_size','tokenizer_type','tokenizer_class','byte_fallback','special_tokens_count','added_tokens_count','bos_token','eos_token','pad_token','unk_token','bos_token_id','eos_token_id','pad_token_id','add_bos_token','tokenizer_files_bytes','chat_template_style','chat_template_chars','has_chat_template'];
  var h='<div class="dh"><div><p style="margin:0 0 6px"><a href="'+Z.link('tokenizers')+'">← All tokenizers</a></p><h2>'+esc(t.name)+' tokenizer <small style="font-weight:400;color:var(--mute)">'+Z.group(t.vocab)+' tokens</small></h2><div class="sub"><span>'+t.ms.length+' model'+(t.ms.length>1?'s':'')+'</span><span>'+esc(t.type||'type unknown')+'</span><span>first seen in <a href="'+esc(Z.link('model',f.slug))+'">'+esc(f.slug)+'</a> '+esc(f.rel||'')+'</span></div></div></div>';
  /* spec: value per key, with a note where the models sharing it disagree */
  var rows=keys.map(function(k){var c={};t.ms.forEach(function(m){var v=P(m,k);if(v!=null&&v!=='')c[v]=(c[v]||0)+1});var vs=Object.keys(c);if(!vs.length)return '';
    vs.sort(function(a,b){return c[b]-c[a]});
    var cells=vs.slice(0,4).map(function(v){var r=Z.val(isNaN(+v)||v===''?v:+v,k,(Z.SPEC[k]||{}).unit);var vh=k==='vocab_size'?vlink(+v):k==='byte_fallback'?bf(v):r?r.html:esc(v);
      return vh+(vs.length>1?' <small style="color:var(--mute)">'+c[v]+' of '+t.ms.length+'</small>':'')}).join(' · ');
    return '<tr><td>'+Z.keyHtml(k)+'</td><td>'+cells+'</td></tr>'}).join('');
  h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Specification <small>from the tokenizer files of the models below; where they differ the counts are shown</small></h3><div class="tw"><table><tbody>'+rows+'</tbody></table></div></section>';
  /* languages claimed by the models */
  var lc={};t.ms.forEach(function(m){((m.lang&&m.lang.c)||[]).forEach(function(x){(lc[x.l]=lc[x.l]||{})[m.slug]=1})});
  var ls=Object.keys(lc).sort(function(a,b){return Object.keys(lc[b]).length-Object.keys(lc[a]).length||a<b?-1:1});
  if(ls.length)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Languages <small>claimed by the models that use it, by number of models</small></h3><div class="chips">'+ls.slice(0,60).map(function(l){return '<a class="fl vchip" href="'+esc(Z.link('lang',l))+'" title="'+Object.keys(lc[l]).length+' of '+t.ms.length+' models">'+esc(l)+' <small>'+Object.keys(lc[l]).length+'</small></a>'}).join('')+(ls.length>60?'<span class="empty">+'+(ls.length-60)+' more</span>':'')+'</div></section>';
  h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Models sharing it <small>'+t.ms.length+', oldest first</small></h3>'+
    Z.tbl(['Model','Organization','Released','>Total','Chat template','Openness'],t.ms.map(function(m){return '<tr><td><a href="'+esc(Z.link('model',m.slug))+'">'+esc(m.slug)+'</a></td><td>'+esc(m.org||'·')+'</td><td>'+esc(m.rel||'·')+'</td><td class="num">'+(m.ptot?Z.fmt.params(m.ptot):'·')+'</td><td><small>'+esc(P(m,'chat_template_style')||'·')+'</small></td><td>'+esc(Z.lab(m.cls))+'</td></tr>'}))+'</section>';
  var sib=L.filter(function(x){return x!==t&&(x.type===t.type&&Math.abs(Math.log(x.vocab/t.vocab))<0.1)}).slice(0,12);
  if(sib.length)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Similar tokenizers <small>same type, vocabulary within 10%</small></h3><div class="chips">'+sib.map(function(x){return '<span class="fl vchip">'+tlink(x)+' <small>'+x.ms.length+'</small></span>'}).join('')+'</div></section>';
  el.innerHTML=h}
function render(el,arg,params){return Z.data.catalog().then(function(cat){return arg?one(el,cat,arg):list(el,cat,params||{})})}
Z.view('tokenizers',{title:'Tokenizers',group:'models',render:render});
Z.view('tokenizer',{title:'Tokenizer',group:'models',render:render});
})();
