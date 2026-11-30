/* learn.js: learning path (#/learn): the next significant papers you have not read, prerequisites first. Data: GET /api/learn (py/open_api.py),
   POST /api/paper-read {id, read} -> seeds/paper_read.csv. Also Z.readBtn(el, ax): the mark-as-read button on #/paper and #/read. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,ST=document.createElement('style');
ST.textContent='.rdbtn{font:inherit;font-size:12px;padding:2px 10px;border:1px solid var(--line);border-radius:99px;background:var(--bg);color:var(--ink);cursor:pointer}.rdbtn[aria-pressed="true"]{background:var(--c2);color:var(--accent-ink);border-color:var(--c2)}';document.head.appendChild(ST);
function post(id,read){return fetch('api/paper-read',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:id,read:read})}).then(function(r){return r.json().then(function(j){if(!r.ok||!j.ok)throw new Error(j.error||r.status)})})}
function btn(ax,on,cb){var b=document.createElement('button');b.className='rdbtn';b.type='button';
  function draw(){b.setAttribute('aria-pressed',on);b.textContent=on?'✓ read':'mark as read';b.title=on?'Click to mark as unread':'Saved in seeds/paper_read.csv; feeds the learning path'}
  draw();b.onclick=function(){b.disabled=true;post(ax,!on).then(function(){on=!on;draw();if(cb)cb(on)}).catch(function(e){b.title='Not saved: '+e.message}).then(function(){b.disabled=false})};return b}
Z.readBtn=function(el,ax){var host=el.querySelector('.sub')||el.querySelector('h2');if(!host)return;
  fetch('api/learn?read=1').then(function(r){return r.ok?r.json():null}).catch(function(){return null}).then(function(D){
    var on=!!(D&&D.read_list&&D.read_list.indexOf(ax)>=0);host.appendChild(btn(ax,on))})};
function row(p,i,done){
  var d=document.createElement('div');d.style.cssText='border-top:1px solid var(--line);padding:10px 0';
  var ideas=p.ideas.length?p.ideas.map(function(x){return '<a class="fl vchip" href="'+esc(Z.link('idea',x.slug))+'">'+esc(x.name)+(x.claims?' <small>'+x.claims+'</small>':'')+'</a>'}).join(''):'';
  d.innerHTML='<div><span class="mono" style="color:var(--mute)">'+(i+1)+'.</span> '+(Z.ico?Z.ico('l',p.labelled):'')+'<b><a href="'+esc(Z.link('paper',p.ax))+'">'+esc(p.t||p.ax)+'</a></b> <small style="color:var(--mute)">'+(p.y||'')+' · '+(p.c||0).toLocaleString('en-US')+' citations ('+p.c24.toLocaleString('en-US')+' in 24 months) · cited by '+p.b+' model reports</small>'+(i===0?' <b style="color:var(--c2)">read next</b>':'')+'</div>'+
    (p.need.length?'<div style="font-size:12px;color:var(--c3)">builds on: '+p.need.map(function(n){return '<a href="'+esc(Z.link('paper',n.ax))+'">'+esc(n.t||n.ax)+'</a>'}).join('; ')+'</div>':'')+
    '<div style="font-size:13px;max-width:110ch;margin:3px 0"><span style="color:var(--mute)">Why it matters: </span>'+(p.why?esc(p.why):esc(p.abs||'no abstract'))+'</div>'+
    '<div style="font-size:12px"><span style="color:var(--mute)">Ideas it introduces: </span>'+(ideas||(p.labelled?'<span style="color:var(--mute)">none matched</span>':'<span style="color:var(--mute)">not labelled yet: abstract shown above; label it with scripts/pilot/label_v3.py (docs/PAPERS.md) or open <a href="'+esc(Z.link('read',p.ax))+'">the reading view</a></span>'))+'</div>';
  var a=document.createElement('div');a.style.marginTop='4px';a.appendChild(btn(p.ax,false,function(on){if(on)d.style.opacity='.45';else d.style.opacity='';done(on)}));d.appendChild(a);return d}
Z.view('learn',{title:'Learn',nav:true,render:function(el){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return fetch('api/learn').then(function(r){if(!r.ok)throw new Error('api/learn '+r.status);return r.json()}).then(function(D){
    el.innerHTML='<section class="panel detail"><h2>Learning path</h2><p style="color:var(--mute);max-width:90ch;margin:4px 0">One paper at a time. Candidates: papers cited by 5+ model reports, 800+ citations in the last 24 months, or already labelled; '+D.candidates+' in all, '+D.unread+' unread ('+D.labelled_unread+' labelled), '+D.read+' read. Labelled papers come first; a paper’s unread significant references come before it. Marking a paper read saves it to seeds/paper_read.csv.</p><div id="lp"></div></section>';
    var box=el.querySelector('#lp');D.path.forEach(function(p,i){box.appendChild(row(p,i,function(){}))});
    if(!D.path.length)box.innerHTML='<div class="empty">Nothing left: every significant paper is marked read.</div>'})}});
})();
