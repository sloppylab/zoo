/* search.js: global command palette. Cmd/Ctrl-K or "/" opens it (also ?palette=1 or ?palette=<query> in the hash, for tests). Not a routed view. */
(function(){
var Z=window.Z,esc=Z.esc,KEY='zoo.recent',CAT=null,DS=null,IDX=null,box=null,sel=0,cur=[];
var VIEWS=[['Models','#/models'],['Compare','#/compare'],['Frontier','#/frontier'],['Benchmarks','#/benches'],['GPU fit','#/gpu'],['Datasets','#/datasets'],['Coverage','#/coverage'],['Benchmark divergence','#/divergence'],['What is true OSS','#/oss']];
var CSS='#pal-btn{font:inherit;display:inline-flex;gap:8px;align-items:center;background:none;border:1px solid var(--line);color:var(--mute);padding:6px 10px;border-radius:6px;cursor:pointer}#pal-btn kbd,#pal kbd{font-family:var(--font-mono);font-size:11px;border:1px solid var(--line);border-radius:4px;padding:0 5px;color:var(--mute);background:var(--soft)}'+
'#pal{position:fixed;inset:0;z-index:1000;background:rgba(0,0,0,.5);display:flex;justify-content:center;align-items:flex-start;padding:12vh 16px 0}#pal[hidden]{display:none}'+
'#pal .box{width:min(640px,100%);max-height:70vh;display:flex;flex-direction:column;background:var(--panel);border:1px solid var(--line);border-radius:10px;box-shadow:0 12px 40px rgba(0,0,0,.4);overflow:hidden}'+
'#pal input{border:0;border-bottom:1px solid var(--line);border-radius:0;padding:14px 16px;font-size:16px;background:var(--panel);color:var(--ink);width:100%;font:inherit;font-size:16px;outline:none}'+
'#pal .res{overflow:auto;padding:4px 0}#pal .grp{font-size:11px;text-transform:uppercase;letter-spacing:.05em;color:var(--mute);padding:8px 16px 2px}'+
'#pal a.it{display:flex;justify-content:space-between;gap:12px;padding:6px 16px;color:var(--ink);text-decoration:none;align-items:baseline}#pal a.it[aria-selected="true"]{background:var(--soft);box-shadow:inset 3px 0 0 var(--accent)}'+
'#pal .hint{color:var(--mute);font-size:12px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}#pal mark{background:none;color:var(--accent);font-weight:600}'+
'#pal .foot{border-top:1px solid var(--line);padding:6px 16px;font-size:11px;color:var(--mute);display:flex;gap:14px;flex-wrap:wrap}';
function recent(){try{var a=JSON.parse(localStorage.getItem(KEY)||'[]');return Array.isArray(a)?a:[]}catch(e){return []}}
function remember(it){try{var a=recent().filter(function(x){return x.href!==it.href});a.unshift({t:it.t,label:it.label,href:it.href,hint:it.hint});localStorage.setItem(KEY,JSON.stringify(a.slice(0,6)))}catch(e){}}
function build(){
  var items=[],benches={};
  CAT.models.forEach(function(m){var v=Z.cls(m);
    items.push({t:'model',slug:m.slug,label:m.slug,alt:(m.name||'')+' '+(m.org||''),href:Z.link('model',m.slug,{}),hint:[(m.org||'').split(/[(\/,]/)[0],m.ptot?Z.fmt.params(m.ptot):null,v.t].filter(Boolean).join(' · ')});
    var seen={};m.evals.forEach(function(e){if(e.bench&&!seen[e.bench]){seen[e.bench]=1;benches[e.bench]=(benches[e.bench]||0)+1}})});
  Object.keys(benches).forEach(function(b){items.push({t:'benchmark',label:b,alt:'',href:Z.link('bench',b),hint:benches[b]+(benches[b]===1?' model':' models')})});
  Object.keys(DS||{}).forEach(function(k){var d=DS[k];items.push({t:'dataset',label:d.name,alt:d.hf_id||'',href:Z.link('dataset',d.id),hint:[Z.lab(d.kind||''),d.size_tokens?Z.fmt.params(d.size_tokens)+' tokens':null].filter(Boolean).join(' · ')})});
  VIEWS.forEach(function(v){items.push({t:'view',label:v[0],alt:'',href:v[1],hint:'page'})});
  IDX=items;
}
/* rank: exact > prefix > word prefix > substring > in-order subsequence; 0 = no match */
function score(it,q){
  var l=it.label.toLowerCase(),a=(it.alt||'').toLowerCase(),s=0;
  if(l===q)s=100;else if(l.indexOf(q)===0)s=80;else if(new RegExp('[\\s\\-_/.:]'+q.replace(/[.*+?^${}()|[\]\\]/g,'\\$&')).test(l))s=60;else if(l.indexOf(q)>=0)s=45;
  else if(a.indexOf(q)>=0)s=30;
  else if(q.length>=3){var i=0,j=0;while(i<l.length&&j<q.length){if(l[i]===q[j])j++;i++}if(j===q.length)s=10}
  return s?s-Math.min(l.length,40)/100:0}
function hl(label,q){var i=label.toLowerCase().indexOf(q);return i<0?esc(label):esc(label.slice(0,i))+'<mark>'+esc(label.slice(i,i+q.length))+'</mark>'+esc(label.slice(i+q.length))}
var CAP={model:8,benchmark:5,dataset:5,view:4},ORDER=['model','benchmark','dataset','view'],NAMES={model:'Models',benchmark:'Benchmarks',dataset:'Datasets',view:'Views'};
function results(q){
  q=q.trim().toLowerCase();
  if(!q){var r=recent().map(function(x){return {t:x.t||'recent',label:x.label,href:x.href,hint:x.hint,rec:1}});
    return {groups:[['Recent',r],['Views',IDX.filter(function(i){return i.t==='view'}).slice(0,6)]].filter(function(g){return g[1].length})}}
  var by={};IDX.forEach(function(it){var s=score(it,q);if(s>0)(by[it.t]=by[it.t]||[]).push([s,it])});
  return {groups:ORDER.filter(function(t){return by[t]}).sort(function(a,b){return by[b][0]&&by[a][0]?Math.max.apply(0,by[b].map(function(x){return x[0]}))-Math.max.apply(0,by[a].map(function(x){return x[0]})):0}).map(function(t){
    return [NAMES[t]+' ('+by[t].length+')',by[t].sort(function(a,b){return b[0]-a[0]}).slice(0,CAP[t]).map(function(x){return x[1]})]})}}
function draw(){
  var q=$i().value,R=results(q),h='';cur=[];
  R.groups.forEach(function(g){h+='<div class="grp">'+esc(g[0])+'</div>';g[1].forEach(function(it){h+='<a class="it" role="option" href="'+esc(it.href)+'" data-i="'+cur.length+'" aria-selected="false"><span>'+(q.trim()?hl(it.label,q.trim().toLowerCase()):esc(it.label))+'</span><span class="hint">'+esc(it.hint||'')+'</span></a>';cur.push(it)})});
  if(!cur.length)h='<div class="grp">No matches for "'+esc(q)+'"</div><div class="hint" style="padding:4px 16px 10px;white-space:normal">Search covers model slugs and names, benchmark names, dataset names and Hugging Face ids, and page names. Try fewer letters or part of a name.</div>';
  box.querySelector('.res').innerHTML=h;sel=0;mark();
  box.querySelectorAll('a.it').forEach(function(a){a.onmouseenter=function(){sel=+a.dataset.i;mark(true)};a.onclick=function(){remember(cur[+a.dataset.i]);close()}});
}
function $i(){return box.querySelector('input')}
function mark(nohook){box.querySelectorAll('a.it').forEach(function(a){var on=+a.dataset.i===sel;a.setAttribute('aria-selected',on);if(on&&!nohook)a.scrollIntoView({block:'nearest'})})}
function open(q){
  if(!box)return;box.hidden=false;$i().value=q||'';
  Promise.all([Z.data.catalog(),Z.data.datasets().catch(function(){return {}})]).then(function(r){if(!IDX){CAT=r[0];DS=r[1];build()}draw()});
  $i().focus();
}
function close(){if(box)box.hidden=true}
function go(it,shift){
  if(!it)return;
  if(shift&&it.t==='model'){if(!Z.pick.add(it.slug))alert('Compare holds at most '+Z.pick.max+' models.');flash(it.slug);return}
  remember(it);close();location.hash=it.href}
function flash(slug){var a=box.querySelector('a[aria-selected="true"] .hint');if(a)a.textContent='added to compare ('+Z.pick.list().length+'/'+Z.pick.max+')'}
function init(){
  var st=document.createElement('style');st.textContent=CSS;document.head.appendChild(st);
  box=document.createElement('div');box.id='pal';box.hidden=true;box.innerHTML='<div class="box" role="dialog" aria-label="Search"><input type="text" placeholder="Search models, datasets, benchmarks, views" autocomplete="off" spellcheck="false" aria-label="Search"><div class="res" role="listbox"></div><div class="foot"><span><kbd>↑</kbd> <kbd>↓</kbd> move</span><span><kbd>Enter</kbd> open</span><span><kbd>Shift</kbd>+<kbd>Enter</kbd> add model to compare</span><span><kbd>Esc</kbd> close</span></div></div>';
  document.body.appendChild(box);
  box.onmousedown=function(e){if(e.target===box)close()};
  $i().oninput=draw;
  $i().onkeydown=function(e){
    if(e.key==='ArrowDown'){e.preventDefault();sel=Math.min(cur.length-1,sel+1);mark()}
    else if(e.key==='ArrowUp'){e.preventDefault();sel=Math.max(0,sel-1);mark()}
    else if(e.key==='Enter'){e.preventDefault();go(cur[sel],e.shiftKey)}
    else if(e.key==='Escape'){e.preventDefault();close()}};
  document.addEventListener('keydown',function(e){
    var t=e.target,typing=t&&(t.tagName==='INPUT'||t.tagName==='TEXTAREA'||t.tagName==='SELECT'||t.isContentEditable);
    if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==='k'){e.preventDefault();box.hidden?open():close()}
    else if(e.key==='/'&&!typing&&!e.metaKey&&!e.ctrlKey&&box.hidden){e.preventDefault();open()}
    else if(e.key==='Escape'&&!box.hidden)close()});
  var slot=document.getElementById('srch-slot')||document.querySelector('header .nav');
  if(slot){var b=document.createElement('button');b.id='pal-btn';b.type='button';b.title='Search models, datasets, benchmarks (/ or Ctrl/Cmd-K)';b.innerHTML='<svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="5" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M11 11l3.5 3.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg><span>Search models, datasets…</span><kbd>/</kbd>';b.onclick=function(){open()};slot.appendChild(b)}
  var m=/[?&]palette=([^&]*)/.exec(location.hash);if(m)open(m[1]==='1'?'':decodeURIComponent(m[1]));
}
if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',init);else init();
})();
