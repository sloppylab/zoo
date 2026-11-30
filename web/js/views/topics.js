/* topics.js: saved topics (#/topics list, #/topic/<slug> page) and the "Save as topic" button on #/papers search results.
   Data: GET /api/topics, GET /api/topic?slug= (py/topics_api.py), POST /api/topic {slug,name,focus,queries,seeds,include,exclude} -> seeds/topics.csv.
   Read status is shared with #/learn (seeds/paper_read.csv, POST /api/paper-read). */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
function post(url,b){return fetch(url,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(b)}).then(function(r){return r.json().then(function(j){if(!r.ok||!j.ok)throw new Error(j.error||r.status);return j})})}
function slugify(s){return String(s).toLowerCase().replace(/[^a-z0-9]+/g,'-').replace(/^-+|-+$/g,'').slice(0,60)||'topic'}
var KC={seed:'var(--c1)',words:'var(--c2)',meaning:'var(--c3)',neighbour:'var(--c3)',cites:'var(--c4)',cited:'var(--c4)'};
var TI={seed:'M8 2.5l1.7 3.5 3.8.5-2.8 2.6.7 3.8L8 11.1l-3.4 1.8.7-3.8L2.5 6.5l3.8-.5z',words:'M3 4.5h10M3 8h10M3 11.5h6',meaning:'M8 2.5a4 4 0 0 0-2 7.4V11h4V9.9A4 4 0 0 0 8 2.5zM6.5 13.5h3',neighbour:'M4 4.5a1.5 1.5 0 1 0 0 .01M12 4.5a1.5 1.5 0 1 0 0 .01M8 12a1.5 1.5 0 1 0 0 .01M5.2 5.5 7 10.7M10.8 5.5 9 10.7',cites:'M3 8h9M9 4.5 12.5 8 9 11.5',cited:'M13 8H4M7 4.5 3.5 8 7 11.5'};
var TL={seed:'seed paper',words:'matches the query words',meaning:'close in meaning to a query',neighbour:'near the seed papers (vectors)',cites:'cites a seed paper',cited:'cited by a seed paper'};
function chip(w){var col=KC[w.k]||'var(--mute)',txt=w.k==='words'||w.k==='meaning'?w.t:w.k==='cites'||w.k==='cited'?w.t.replace(/^(cites|cited by) /,''):'';
  var tip=(TL[w.k]||w.k)+': '+w.t+(w.r?' (rank '+w.r+')':'');
  return '<span title="'+esc(tip)+'" style="display:inline-flex;gap:4px;align-items:flex-start;margin:1px 12px 1px 0"><svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="'+col+'" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" style="flex:none;margin-top:3px" aria-label="'+esc(TL[w.k]||w.k)+'"><path d="'+(TI[w.k]||TI.words)+'"/></svg>'+(txt?'<span>'+esc(txt.length>60?txt.slice(0,59)+'…':txt)+'</span>':'')+'</span>'}
Z.view('topics',{title:'Topics',nav:true,render:function(el){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return fetch('api/topics').then(function(r){if(!r.ok)throw new Error('api/topics '+r.status);return r.json()}).then(function(D){
    el.innerHTML='<section class="panel detail"><h2>Topics</h2><p style="color:var(--mute);max-width:90ch;margin:4px 0">A topic is saved in seeds/topics.csv: queries, seed papers, include and exclude words. Its papers are the query hits, the meaning neighbours of the seeds and their citation neighbours, fused. Save one from any search on <a href="'+esc(Z.link('papers'))+'">Papers</a>.</p>'+
      Z.tbl(['Topic','Focus','>Seeds','>Queries','>Seeds read'],D.topics.map(function(t){return '<tr><td><a href="'+esc(Z.link('topic',t.slug))+'"><b>'+esc(t.name)+'</b></a></td><td style="max-width:600px;font-size:13px">'+esc(t.focus)+'</td><td class="num">'+t.seeds+'</td><td class="num">'+t.queries+'</td><td class="num">'+t.seeds_read+'</td></tr>'}),'No topics yet.')+'</section>'})}});
Z.view('topic',{title:'Topic',nav:false,group:'topics',render:function(el,slug){
  if(!slug){location.replace(Z.link('topics'));return}
  el.innerHTML='<section class="panel detail"><div class="empty">Loading the topic (searching, meaning neighbours, citations)…</div></section>';
  return fetch('api/topic?slug='+encodeURIComponent(slug)).then(function(r){if(!r.ok)throw new Error('no such topic');return r.json()}).then(function(D){
    var T=D.topic,flt='all',ps=D.papers;
    el.innerHTML='<section class="panel detail"><h2>'+esc(T.name)+' <small style="font-weight:400;color:var(--mute)"><a href="'+esc(Z.link('topics'))+'">all topics</a></small></h2><p style="max-width:100ch;margin:4px 0">'+esc(T.focus)+'</p>'+
      '<p style="font-size:12px;color:var(--mute);max-width:110ch">Queries: '+T.queries.map(function(q){return '<code>'+esc(q)+'</code>'}).join(' · ')+'<br>Seeds ('+D.seeds_found+' of '+T.seeds.length+' found): '+T.seeds.map(function(s){return '<a href="'+esc(Z.link('paper',s))+'">'+esc(s)+'</a>'}).join(' ')+
      '<br>Must mention one of: '+esc(T.include.join(', '))+' · dropped when they mention: '+esc(T.exclude.join(', '))+'<br>Meaning neighbours from vectors <code>'+esc(D.vectors||'none')+'</code>. '+D.total+' papers, top '+ps.length+' shown.</p>'+
      '<div class="chips" id="tf"></div><div id="tl"></div></section>';
    var tf=el.querySelector('#tf'),tl=el.querySelector('#tl');
    function draw(){
      tf.innerHTML=['all','unread','new','read'].map(function(f){var n=f==='all'?ps.length:ps.filter(function(p){return p.status===f}).length;return '<a class="chip'+(flt===f?' on':'')+'" href="#" data-f="'+f+'" style="'+(flt===f?'font-weight:600':'')+'">'+f+' <small>'+n+'</small></a>'}).join(' ');
      tf.querySelectorAll('a').forEach(function(a){a.onclick=function(e){e.preventDefault();flt=a.dataset.f;draw()}});
      tl.innerHTML='';
      ps.filter(function(p){return flt==='all'||p.status===flt}).forEach(function(p,i){
        var d=document.createElement('div');d.style.cssText='border-top:1px solid var(--line);padding:8px 0';
        d.innerHTML='<div><span class="mono" style="color:var(--mute)">'+(i+1)+'.</span> <b><a href="'+esc(Z.link('paper',p.ax))+'">'+esc(p.t||p.ax)+'</a></b> <small style="color:var(--mute)">'+(p.y||'')+' · '+(p.c==null?'':p.c.toLocaleString('en-US')+' citations · ')+'arXiv '+esc(p.ax)+'</small> '+(p.status==='new'?'<span class="vchip" style="border-color:var(--c2);color:var(--c2)">new</span>':'')+'</div><div class="chips" style="margin:3px 0">'+p.why.map(chip).join('')+'</div>';
        var b=document.createElement('button');b.className='rdbtn';b.type='button';var on=p.status==='read';
        function lab(){b.setAttribute('aria-pressed',on);b.textContent=on?'✓ read':'mark as read';d.style.opacity=on?'.5':''}lab();
        b.onclick=function(){b.disabled=true;post('api/paper-read',{id:p.ax,read:!on}).then(function(){on=!on;p.status=on?'read':'unread';lab()}).catch(function(e){b.title='Not saved: '+e.message}).then(function(){b.disabled=false})};
        d.appendChild(b);tl.appendChild(d)})}
    draw()}).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(e.message)+'</div></section>'})}});
/* "Save as topic" on #/papers search results: Z.saveTopic(el, query) adds the button next to the result count. */
Z.saveTopic=function(el,q){var p=el.querySelector('section.panel:last-of-type p');if(!p||el.querySelector('#svtopic'))return;
  var b=document.createElement('button');b.id='svtopic';b.type='button';b.className='rdbtn';b.textContent='Save as topic';b.style.marginLeft='8px';p.appendChild(b);
  b.onclick=function(){var name=prompt('Topic name',q);if(!name)return;
    post('api/topic',{slug:slugify(name),name:name,focus:'Saved from the search: '+q,queries:[q],seeds:[],include:[],exclude:[]}).then(function(){Z.go('topic',slugify(name))}).catch(function(e){alert('Not saved: '+e.message)})}};
})();
