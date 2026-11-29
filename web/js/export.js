/* export.js: downloads on every view. A bar "Download CSV · JSON" on table views (server: GET /api/export, every row has source_url; BibTeX for papers:
   GET /api/bibtex) and a "download SVG" button on every chart (standalone file: CSS variables and class styles are inlined). Self-contained: watches #app. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var st=document.createElement('style');st.textContent='.xbar{display:flex;gap:10px;justify-content:flex-end;align-items:center;font-size:12px;color:var(--mute);margin:0 0 6px}.xbar a{color:var(--mute);text-decoration:underline dotted}.xbar a:hover{color:var(--fg,inherit)}.xsvg{position:absolute;top:2px;right:2px;font-size:11px;padding:1px 6px;border:1px solid var(--line);border-radius:4px;background:var(--bg,#fff);color:var(--mute);cursor:pointer;opacity:0;transition:opacity .15s;z-index:3}*:hover>.xsvg,.xsvg:focus{opacity:1}';document.head.appendChild(st);
var KEEP=['k','w','sort','have','ax','q','status','contested','basis'];
function qs(o){return Object.keys(o).filter(function(k){return o[k]!=null&&o[k]!==''}).map(function(k){return k+'='+encodeURIComponent(o[k])}).join('&')}
function spec(){
  var c=Z.params(),P=c.params||{},v=c.view,a=c.arg,sub={};
  KEEP.forEach(function(k){if(P[k])sub[k]=P[k]});
  var L=[];
  var T=function(label,t,extra){L.push({label:label,t:t,q:Object.assign({t:t},extra||{})})};
  if(v==='models'||v==='model'){T('models','models');if(v==='model'&&a)T('results of '+a,'results',{model:a})}
  else if(v==='datasets'||v==='dataset')T('datasets','datasets');
  else if(v==='benches'||v==='bench'){T('benchmarks','benchmarks');if(v==='bench'&&a)T('results of '+a,'results',{bench:a});else T('all results','results')}
  else if(v==='papers'){T('papers','papers',sub);L.bib={ids:null,q:sub}}
  else if(v==='paper'&&a)L.bib={ids:a};
  else if(v==='ideas')T('ideas','ideas',sub);
  else if(v==='idea'&&a){T('results of this idea','idea-results',{slug:a})}
  else if(v==='open'||v==='graph'||v==='learn')T('all idea results','idea-results');
  return L;
}
function bar(){
  var app=document.getElementById('app');if(!app)return;var pane=app.querySelector('.pane')||app;
  var L=spec(),sig=location.hash,old=document.getElementById('xbar');
  if(old&&old.dataset.sig===sig&&old.parentNode===pane)return;
  if(old)old.remove();
  if(!L.length&&!L.bib)return;
  var h=L.map(function(x){return '<span>'+esc(x.label)+': <a href="api/export?'+qs(Object.assign({fmt:'csv'},x.q))+'" download>CSV</a> · <a href="api/export?'+qs(Object.assign({fmt:'json'},x.q))+'" download>JSON</a></span>'}).join('');
  if(L.bib){
    if(L.bib.ids)h+='<span><a href="api/bibtex?id='+encodeURIComponent(L.bib.ids)+'" download>BibTeX</a></span>';
    else h+='<span><a href="#" data-bib="1" title="BibTeX of the papers listed (up to 2000)">BibTeX of this list</a></span>'}
  var d=document.createElement('div');d.id='xbar';d.className='xbar';d.dataset.sig=sig;d.innerHTML=h;pane.insertBefore(d,pane.firstChild);
  var b=d.querySelector('[data-bib]');
  if(b)b.onclick=function(e){e.preventDefault();var P=Z.params().params||{},o={};KEEP.forEach(function(k){if(P[k])o[k]=P[k]});o.n=2000;
    fetch('api/papers?'+qs(o)).then(function(r){return r.json()}).then(function(j){var ids=(j.papers||[]).map(function(p){return p.ax}).filter(Boolean).slice(0,2000);
      return fetch('api/bibtex?id='+ids.join(',')).then(function(r){return r.blob()})}).then(function(bl){save(bl,'zoo-papers.bib')})}
}
function save(blob,name){var a=document.createElement('a');a.href=URL.createObjectURL(blob);a.download=name;document.body.appendChild(a);a.click();setTimeout(function(){URL.revokeObjectURL(a.href);a.remove()},500)}
var PROPS=['fill','stroke','stroke-width','stroke-dasharray','opacity','font-family','font-size','font-weight','text-anchor','dominant-baseline','fill-opacity','stroke-opacity'];
function standalone(svg){
  var cl=svg.cloneNode(true),A=svg.querySelectorAll('*'),B=cl.querySelectorAll('*');
  var bg=getComputedStyle(document.body).backgroundColor;
  function inl(a,b){var cs=getComputedStyle(a),s=PROPS.map(function(p){return p+':'+cs.getPropertyValue(p)}).join(';');b.setAttribute('style',s+';'+(b.getAttribute('style')||'').replace(/var\([^)]*\)/g,''))}
  inl(svg,cl);for(var i=0;i<A.length;i++)inl(A[i],B[i]);
  var r=svg.getBoundingClientRect();
  if(!cl.getAttribute('viewBox'))cl.setAttribute('viewBox','0 0 '+Math.round(r.width)+' '+Math.round(r.height));
  cl.setAttribute('xmlns','http://www.w3.org/2000/svg');cl.setAttribute('width',Math.round(r.width));cl.setAttribute('height',Math.round(r.height));
  cl.style.background=bg;
  return '<?xml version="1.0" encoding="UTF-8"?>\n'+cl.outerHTML;
}
function decorate(){
  document.querySelectorAll('#app svg').forEach(function(s){
    if(s.dataset.xs||s.closest('button,a,.xbar,nav,header'))return;
    var r=s.getBoundingClientRect();if(r.width<140||r.height<50)return;
    s.dataset.xs='1';var p=s.parentNode;if(!p)return;
    if(getComputedStyle(p).position==='static')p.style.position='relative';
    var b=document.createElement('button');b.type='button';b.className='xsvg';b.textContent='download SVG';b.title='Save this chart as a standalone SVG file';
    b.onclick=function(e){e.preventDefault();e.stopPropagation();var n=(s.getAttribute('aria-label')||Z.params().view||'chart').replace(/[^A-Za-z0-9]+/g,'-').slice(0,40);save(new Blob([standalone(s)],{type:'image/svg+xml'}),'zoo-'+n+'.svg')};
    p.appendChild(b)});
}
var t=null;function tick(){clearTimeout(t);t=setTimeout(function(){try{bar();decorate()}catch(e){}},150)}
function boot(){var app=document.getElementById('app');if(!app)return;new MutationObserver(function(m){if(m.every(function(x){return x.target.closest&&x.target.closest('#xbar')}))return;tick()}).observe(app,{childList:true,subtree:true});window.addEventListener('hashchange',tick);tick()}
if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',boot);else boot();
})();
