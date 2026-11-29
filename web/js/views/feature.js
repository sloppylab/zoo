/* feature.js: one page per architecture feature. Route: #/feature/<facet>/<value>   e.g. #/feature/pos/YaRN, #/feature/p.load_balancing/noaux_tc
   Description, paper and code links come from seeds/arch_concepts.csv (GET /api/concepts); the model list and adoption chart are computed from the catalog
   with the same feat() logic as the Models filters. A value without a CSV row still gets a page. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,FA=Z.facet;
var CON=null;
function concepts(){return CON||(CON=fetch('api/concepts').then(function(r){return r.ok?r.json():[]}).catch(function(){return []}))}
/* values that are the same feature under two facets */
var ALIAS={'attn/Engram':['engram','yes']};
/* features that have no detector yet: the page says so instead of listing every model */
var UNDETECTED={};
var SPECIAL={'mtp/yes':function(f){return f.mtp>0},'shared/yes':function(f){return f.shared>0},'topk/yes':function(f){return f.topk>0}};
function norm(facet,value){
  if(facet==='p.attn_output_gate'&&/^(1|true|yes)$/i.test(String(value)))value='true';
  var a=ALIAS[facet+'/'+value];return a?{facet:a[0],value:a[1]}:{facet:facet,value:String(value)}}
function matcher(facet,value){
  var k=facet+'/'+value;
  if(UNDETECTED[k])return null;
  if(SPECIAL[k])return function(m){return SPECIAL[k](FA.feat(m))};
  if(facet.indexOf('p.')===0)return function(m){return FA.paramMatch(m,facet.slice(2),value==='true'?'true':value)||(value==='true'&&FA.paramMatch(m,facet.slice(2),'1'))};
  if(!FA.known(facet))return null;
  return function(m){return FA.match(m,facet,value)}}
function label(facet,value){return FA.known(facet)?FA.label(facet):facet.replace(/^p\./,'').replace(/_/g,' ')}
function findRow(rows,facet,value){var l=String(value).toLowerCase();return rows.filter(function(r){return r.facet===facet&&r.value.toLowerCase()===l})[0]||null}
function featChip(rows,ref){
  var i=ref.indexOf('/'),f,v;
  if(i>0&&/^[\w.]+$/.test(ref.slice(0,i))){f=ref.slice(0,i);v=ref.slice(i+1)}
  else{var r=rows.filter(function(x){return x.value===ref})[0];if(!r)return '';f=r.facet;v=r.value}
  var r2=findRow(rows,f,v),t=r2?r2.value:v;
  return '<a class="fl vchip" href="'+esc(Z.featLink(f,v))+'" title="'+esc(r2?r2.title:label(f,v)+': '+v)+'">'+esc(t)+'</a>'}
function ext(u,t){return '<a href="'+esc(u)+'" target="_blank" rel="noopener">'+esc(t)+'</a>'}
function monthKey(s){return s&&/^\d{4}-\d{2}/.test(s)?s.slice(0,7):null}
function nextMonth(k){var y=+k.slice(0,4),m=+k.slice(5,7)+1;if(m>12){m=1;y++}return y+'-'+(m<10?'0':'')+m}
function chart(hit,all){
  var by={},tot={},mn=null,mx=null;
  all.forEach(function(m){var k=monthKey(m.rel);if(!k)return;tot[k]=(tot[k]||0)+1;if(mn==null||k<mn)mn=k;if(mx==null||k>mx)mx=k});
  hit.forEach(function(m){var k=monthKey(m.rel);if(k)by[k]=(by[k]||0)+1});
  if(!mn||!Object.keys(by).length)return '<div class="empty">No release dates to chart.</div>';
  var start=Object.keys(by).sort()[0];if(start>mn){var a=(+start.slice(0,4))*12+ +start.slice(5,7)-1-3,y=Math.floor(a/12),mo=a%12+1;mn=(y+'-'+(mo<10?'0':'')+mo)}
  var ks=[];for(var k=mn;k<=mx&&ks.length<120;k=nextMonth(k))ks.push(k);
  var W=640,H=150,L=28,B=22,T=8,iw=W-L-4,bw=iw/ks.length,max=Math.max.apply(null,ks.map(function(k){return by[k]||0}))||1;
  var s='<svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="Models with this feature by release month" style="width:100%;max-width:'+W+'px;height:auto">';
  [0,Math.ceil(max/2),max].filter(function(v,i,a){return a.indexOf(v)===i}).forEach(function(v){var y=T+(H-T-B)*(1-v/max);s+='<line x1="'+L+'" x2="'+(W-4)+'" y1="'+y+'" y2="'+y+'" stroke="var(--line)"/><text x="'+(L-4)+'" y="'+(y+3)+'" text-anchor="end" font-size="10" fill="var(--mute)">'+v+'</text>'});
  ks.forEach(function(k,i){var n=by[k]||0,h=(H-T-B)*n/max,x=L+i*bw;
    s+='<rect x="'+(x+1).toFixed(1)+'" y="'+(H-B-h).toFixed(1)+'" width="'+Math.max(1,bw-2).toFixed(1)+'" height="'+h.toFixed(1)+'" fill="var(--c1)"><title>'+k+': '+n+' of '+(tot[k]||0)+' models released</title></rect>';
    if(k.slice(5)==='01'||i===0)s+='<text x="'+x.toFixed(1)+'" y="'+(H-6)+'" font-size="10" fill="var(--mute)">'+k.slice(0,4)+'</text>'});
  return s+'</svg>'}
function render(el,facet0,params,rest){
  var n=norm(facet0,rest||'');
  if(!n.value){el.innerHTML='<div class="empty">Pick a feature, for example <a href="'+esc(Z.featLink('attn','MLA'))+'">MLA</a> or <a href="'+esc(Z.featLink('pos','YaRN'))+'">YaRN</a>.</div>';return}
  var facet=n.facet,value=n.value;
  return Promise.all([Z.data.catalog(),concepts()]).then(function(a){
    var CAT=a[0],rows=a[1],row=findRow(rows,facet,value),M=CAT.models;
    var withCfg=M.filter(function(m){return m.params&&m.params.length}),mt=matcher(facet,value),hit=[];
    if(mt)hit=withCfg.filter(function(m){try{return mt(m)}catch(e){return false}});
    hit.sort(function(x,y){return (y.rel||'').localeCompare(x.rel||'')});
    var title=row?row.title:label(facet,value)+': '+value;
    var h='<div class="dh"><div><p style="margin:0 0 6px"><a href="'+Z.link('models')+'">← All models</a></p><h2>'+esc(title)+'</h2><div class="sub"><span>'+esc(label(facet,value))+' = <span class="mono">'+esc(value)+'</span></span>'+(row&&row.group&&row.group!==label(facet,value)?'<span>'+esc(row.group)+'</span>':'')+(row&&row.year?'<span>since '+esc(row.year)+'</span>':'')+'</div>'+
      (row&&row.aka?'<div class="sub"><span>Also known as: '+row.aka.split('|').map(esc).join(', ')+'</span></div>':'')+'</div></div>';
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">What it is</h3>'+(row&&row.summary?'<p style="max-width:80ch;line-height:1.5">'+esc(row.summary)+'</p>':'<div class="note">No description yet. Add a row to <span class="mono">seeds/arch_concepts.csv</span> (facet <span class="mono">'+esc(facet)+'</span>, value <span class="mono">'+esc(value)+'</span>).</div>')+'</section>';
    var links=[];
    if(row&&row.paper_url)links.push('<tr><td>Paper</td><td>'+ext(row.paper_url,row.paper_title||row.paper_url)+(row.year?' <small>('+esc(row.year)+')</small>':'')+'</td></tr>');
    if(row&&row.extra_links)row.extra_links.split('|').forEach(function(e){var i=e.indexOf('=');if(i>0&&/^https?:/.test(e.slice(i+1)))links.push('<tr><td>'+esc(e.slice(0,i))+'</td><td>'+ext(e.slice(i+1),e.slice(i+1).replace(/^https?:\/\/(www\.)?/,''))+'</td></tr>')});
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Read</h3>'+(links.length?'<div class="tw"><table><tbody>'+links.join('')+'</tbody></table></div>':'<div class="empty">No paper or code recorded yet.</div>')+'</section>';
    if(row&&row.config_keys)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">How to spot it in a config <small>config.json keys (registry names where the config key differs)</small></h3><p>'+row.config_keys.split('|').map(function(k){return '<code class="mono" style="margin-right:10px;white-space:nowrap">'+esc(k)+'</code>'}).join('')+'</p></section>';
    var pct=withCfg.length?hit.length/withCfg.length*100:0;
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Adoption <small>'+(mt?hit.length+' of '+withCfg.length+' catalog models with a config ('+(+pct.toPrecision(2))+'%)':'not detected from configs yet')+'</small></h3>';
    if(!mt)h+='<div class="note">The registry has no detector for this feature, so no models are listed. Planned in docs/PLAN.md task 2.4 (feature ontology from configs, tensors and code).</div>';
    else{h+=hit.length?chart(hit,withCfg)+'<div style="font-size:12px;color:var(--mute)">Bars: models released per month that have this feature. First seen: '+esc(hit[hit.length-1].slug)+(hit[hit.length-1].rel?' ('+esc(hit[hit.length-1].rel)+')':'')+'.</div>':'<div class="empty">No catalog model has this value.</div>'}
    h+='</section>';
    if(mt&&row&&Z.adopt)h+='<section class="panel detail" id="adopt-half" style="margin-top:10px"><h3 class="h3">Adoption per half-year <small>share of new open models</small></h3><div class="empty">Loading…</div></section>';
    if(hit.length){
      var cmp=hit.slice(0,6).map(function(m){return m.slug});
      h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Models <small>'+hit.length+', newest first</small></h3><p style="margin:0 0 8px"><a href="'+esc(Z.link('compare',cmp.join(',')))+'">Compare the '+cmp.length+' newest</a> · <a href="'+esc(FA.href(facet,value,{merge:false}))+'">Filter models list</a>'+(hit.length>40?' · <small>showing 40</small>':'')+'</p>'+
      Z.tbl(['Model','Evidence','Organization','Released','Total','Active','Openness'],hit.slice(0,40).map(function(m){var ev=(FA.feat(m).ev||{})[facet+'/'+value];return '<tr><td><a href="'+esc(Z.link('model',m.slug))+'">'+esc(m.slug)+'</a></td><td'+(ev?' title="'+esc(ev)+'"':'')+'><small>'+(ev?(/^inferred/.test(ev)?'inferred from model type':'config'):'')+'</small></td><td>'+Z.dash(m.org&&m.org.split(/[(\/,]/)[0].trim())+'</td><td class="mono">'+Z.dash(m.rel)+'</td><td class="num">'+Z.fmt.params(m.ptot)+'</td><td class="num">'+Z.fmt.params(m.active)+'</td><td>'+esc(Z.cls(m).t)+'</td></tr>'}))+'</section>'}
    if(row&&row.related){var rc=row.related.split('|').map(function(r){return featChip(rows,r)}).filter(Boolean).join('');if(rc)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Related features</h3><div class="chips">'+rc+'</div></section>'}
    var d=FA.fields[facet];
    if(d&&d.kind==='cat'){var cnt={};withCfg.forEach(function(m){d.get(m).forEach(function(v){cnt[v]=(cnt[v]||0)+1})});
      var vs=Object.keys(cnt).sort(function(x,y){return cnt[y]-cnt[x]});
      if(vs.length>1)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Other values of '+esc(label(facet,value))+'</h3><div class="chips">'+vs.map(function(v){return '<a class="fl vchip" href="'+esc(Z.featLink(facet,v))+'">'+esc(v)+' <small>'+cnt[v]+'</small></a>'}).join('')+'</div></section>'}
    el.innerHTML=h;
    var ah=el.querySelector('#adopt-half');if(ah)Z.adopt.one(row,'half').then(function(x){if(x)ah.innerHTML='<h3 class="h3">Adoption per half-year <small>share of new open models</small></h3>'+Z.adopt.panel(x,x.PD)})
  })}
/* shared with trends.js: the same detector the feature page uses, so both pages always agree */
Z.featMatch=function(facet,value){var n=norm(facet,value);return matcher(n.facet,n.value)};
Z.featConcepts=concepts;
Z.view('feature',{title:'Feature',group:'models',render:function(el,arg,params,rest){return render(el,arg,params,rest)}});
})();
