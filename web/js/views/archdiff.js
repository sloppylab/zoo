/* archdiff.js: architecture diff of two models. Route: #/archdiff/<a>,<b>  (?same=1 also shows the rows that are equal)
   Every config key and registry spec of both models (no curated subset), plus the detected architecture features and the layer plan, side by side;
   rows that differ are highlighted and listed first, every scalar value links to the models that share it, every feature to its page. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,FA=Z.facet;
var FEATS=['class','paradigm','arch','attn','block','pos','norm','act','qknorm','ffn','moe','router','shared','topk','mtp','tie','prec','engram'];
function P(m,k){var r=null;for(var i=0;i<m.params.length;i++){var p=m.params[i];if(p.key===k){if(!p.stage)return p.val;if(r==null)r=p.val}}return r}
function J(v){return v==null?'':typeof v==='object'?JSON.stringify(v):String(v)}
function cellVal(v,key,unit){
  if(v==null||v==='')return '<span style="color:var(--na)">—</span>';
  var r=Z.val(v,key,unit);if(!r)return '<span style="color:var(--na)">—</span>';
  var scalar=typeof v!=='object'&&!(typeof v==='string'&&/^[\[{]/.test(v));
  var h=r.title?'<span title="'+esc(r.title)+'">'+r.html+'</span>':r.html;
  if(scalar&&key&&/^[A-Za-z_][\w]*$/.test(key)&&typeof v!=='boolean'){var href=FA.href('p.'+key,v,{merge:false});h='<a class="fl" href="'+esc(href)+'" title="Models with the same value">'+r.html+'</a>'}
  return h}
function featCell(m,f){
  var ft=FA.feat(m),v=ft[f];if(v==null)return '';var a=Array.isArray(v)?v:[v];
  return a.map(function(x){return typeof x==='number'?esc(String(x)):'<a class="fl vchip" href="'+esc(Z.featLink(f,x))+'" title="About this feature">'+esc(x)+'</a>'}).join(' ')}
function featKey(m,f){var v=FA.feat(m)[f];return Array.isArray(v)?v.slice().sort().join('|'):J(v)}
function layerPlan(m){   /* run-length summary of the layer stack: "12 x attention+dense" */
  var runs=[],last=null;(m.layers||[]).forEach(function(l){var k=[l.block_type,l.attention_scope,l.ffn_type].filter(Boolean).join(' + ')||'layer';if(last&&last.k===k)last.n++;else runs.push(last={k:k,n:1})});
  return runs}
function pick(el,A,B,cat){
  var ms=cat.models.filter(function(m){return m.params&&m.params.length}).sort(function(a,b){return a.slug<b.slug?-1:1});
  return '<datalist id="adl">'+ms.map(function(m){return '<option value="'+esc(m.slug)+'">'}).join('')+'</datalist>'+
    '<form class="panel" style="margin-top:10px;display:flex;gap:8px;flex-wrap:wrap;align-items:center" onsubmit="var f=this;location.hash=\'#/archdiff/\'+encodeURIComponent(f.a.value.trim())+\',\'+encodeURIComponent(f.b.value.trim());return false">'+
    '<input name="a" list="adl" placeholder="model A" value="'+esc(A||'')+'" style="min-width:220px"> <b>vs</b> <input name="b" list="adl" placeholder="model B" value="'+esc(B||'')+'" style="min-width:220px"> <button type="submit">Diff</button></form>'}
function render(el,arg,params){
  return Z.data.catalog().then(function(cat){
    var sl=(arg||'').split(',').map(function(s){return s.trim()}).filter(Boolean),all=params&&params.same==='1';
    var hd='<div class="dh"><div><h2>Architecture diff <small style="font-weight:400;color:var(--mute)">every config key and spec of two models, differences first</small></h2></div></div>';
    if(sl.length<2){
      var ex=[['qwen3-8b','qwen3-30b-a3b'],['smollm3-3b','olmo-3-1025-7b'],['deepseek-v4-flash','qwen3.6-35b-a3b']].filter(function(p){return p.every(function(s){return cat.models.some(function(m){return m.slug===s})})});
      el.innerHTML=hd+pick(el,sl[0],'',cat)+'<section class="panel" style="margin-top:10px"><p>Pick two models. Examples: '+ex.map(function(p){return '<a href="'+esc(Z.link('archdiff',p.join(',')))+'">'+esc(p.join(' vs '))+'</a>'}).join(' · ')+'</p></section>';return}
    var a=cat.models.filter(function(m){return m.slug===sl[0]})[0],b=cat.models.filter(function(m){return m.slug===sl[1]})[0];
    if(!a||!b){el.innerHTML=hd+pick(el,sl[0],sl[1],cat)+'<div class="empty">Unknown model: '+esc(!a?sl[0]:sl[1])+'</div>';return}
    var rows=[],nd=0;   /* {sec,k,ha,hb,diff} */
    function add(sec,keyHtml,ha,hb,diff,order){rows.push({sec:sec,k:keyHtml,a:ha,b:hb,d:diff,o:order||0});if(diff)nd++}
    /* identity */
    var idr=[['Organization',a.org,b.org],['Released',a.rel,b.rel],['Total parameters',a.ptot,b.ptot],['Active parameters',a.active,b.active],['Context length',a.ctx,b.ctx],['License',a.lic,b.lic],['Openness',Z.lab(a.cls),Z.lab(b.cls)]];
    idr.forEach(function(r){var f=function(v){return v==null||v===''?'<span style="color:var(--na)">—</span>':typeof v==='number'?Z.bigHtml(v):esc(v)};add('Model',esc(r[0]),f(r[1]),f(r[2]),J(r[1])!==J(r[2]))});
    /* detected features */
    FEATS.forEach(function(f){var ka=featKey(a,f),kb=featKey(b,f);if(!ka&&!kb)return;
      var lbl=FA.known(f)?FA.label(f):f;add('Detected architecture features','<span class="kn">'+esc(lbl)+'</span>',featCell(a,f)||'<span style="color:var(--na)">—</span>',featCell(b,f)||'<span style="color:var(--na)">—</span>',ka!==kb)});
    /* layer plan */
    var la=layerPlan(a),lb=layerPlan(b),lf=function(L){return L.length?L.map(function(r){return r.n+' × '+esc(r.k)}).join('<br>'):'<span style="color:var(--na)">—</span>'};
    if(la.length||lb.length)add('Layer plan','<span class="kn">Layer stack</span>',lf(la),lf(lb),JSON.stringify(la)!==JSON.stringify(lb));
    /* every registry param and config key */
    var keys={},meta={};
    [a,b].forEach(function(m){m.params.forEach(function(p){if(p.key==='kv_cache_bytes_per_token'&&false)return;keys[p.key]=1;meta[p.key]={sec:p.section,unit:p.unit}});Object.keys(m.cfg||{}).forEach(function(k){if(!(k in keys)){keys[k]=1;meta[k]={sec:'config.json (not in the spec catalogue)'}}})});
    var secOrder={};Z.SPECG.forEach(function(g,i){secOrder[g.key||g.id||g.name]=i;if(g.label)secOrder[g.label]=i});
    Object.keys(keys).sort().forEach(function(k){
      var va=P(a,k),vb=P(b,k);if(va==null)va=(a.cfg||{})[k];if(vb==null)vb=(b.cfg||{})[k];
      var sp=Z.SPEC[k],sec=sp&&sp.group?sp.group:meta[k].sec||'other',unit=meta[k].unit||(sp&&sp.unit)||null;
      add(sec,Z.keyHtml(k),cellVal(va,k,unit),cellVal(vb,k,unit),J(va)!==J(vb))});
    var secs=[];rows.forEach(function(r){if(secs.indexOf(r.sec)<0)secs.push(r.sec)});
    var fixed=['Model','Detected architecture features','Layer plan'];
    secs.sort(function(x,y){var fx=fixed.indexOf(x),fy=fixed.indexOf(y);if(fx>=0||fy>=0)return (fx<0?99:fx)-(fy<0?99:fy);return 0});
    var shown=0,body='';
    secs.forEach(function(sec){
      var R=rows.filter(function(r){return r.sec===sec}),D=R.filter(function(r){return r.d}),S=R.filter(function(r){return !r.d});
      var use=D.concat(all?S:[]);if(!use.length)return;shown+=use.length;
      body+='<tr class="gh"><td colspan="3">'+esc(Z.lab(sec))+' <small style="font-weight:400">'+D.length+' differ'+(S.length?', '+S.length+' same'+(all?'':' (hidden)'):'')+'</small></td></tr>'+
        use.map(function(r){return '<tr'+(r.d?' style="background:color-mix(in srgb, var(--c3) 14%, transparent)"':'')+'><td class="k">'+r.k+'</td><td>'+r.a+'</td><td>'+r.b+'</td></tr>'}).join('')});
    function mh(m){return '<a href="'+esc(Z.link('model',m.slug))+'">'+esc(m.name||m.slug)+'</a><small style="display:block;color:var(--mute)">'+esc(m.org||'')+' · '+esc(m.rel||'')+'</small>'}
    var same=rows.length-nd;
    el.innerHTML=hd+pick(el,a.slug,b.slug,cat)+'<section class="panel" style="margin-top:10px"><div class="sub" style="margin-bottom:8px"><span><b>'+nd+'</b> of '+rows.length+' rows differ</span><span>'+same+' same</span>'+
      '<a href="'+esc(Z.link('archdiff',a.slug+','+b.slug,all?{}:{same:'1'}))+'">'+(all?'Only differences':'Show equal rows too')+'</a><a href="'+esc(Z.link('compare',a.slug+','+b.slug))+'">Compare benchmarks and cost</a></div>'+
      '<div class="tw"><table><thead><tr><th>Key</th><th>'+mh(a)+'</th><th>'+mh(b)+'</th></tr></thead><tbody>'+(body||'<tr><td colspan="3" class="empty">No differences.</td></tr>')+'</tbody></table></div>'+
      '<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">Highlighted rows differ. A dash means the registry has no value for that model (not the same as zero). Click a value for all models with it, a feature for its page.</p></section>'})}
Z.view('archdiff',{title:'Architecture diff',group:'models',render:render});
})();
