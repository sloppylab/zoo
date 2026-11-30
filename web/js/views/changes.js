/* changes.js: #/changes, what changed between builds of the live schema (new / removed / changed models, datasets, benchmarks, results, papers, idea results).
   Data: GET /api/changes?days=&kind=&change=&q= (py/changes_api.py: row hashes per entity, only changed rows are stored; snapshot written by build.sh / update.sh). Every item links to its page and its source. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var KINDS=[['','All'],['model','Models'],['dataset','Datasets'],['benchmark','Benchmarks'],['result','Results'],['paper','Papers'],['idea_result','Idea results']];
var CH=[['','All changes'],['added','New'],['removed','Removed'],['changed','Changed values']];
var DAYS=[[1,'Last day'],[7,'Last 7 days'],[30,'Last 30 days']];
function href(l){return l?'#/'+l.split('/').map(encodeURIComponent).join('/'):null}
function item(x){
  var tag={added:'new',removed:'removed',changed:'changed'}[x.change],col={added:'var(--c3)',removed:'var(--c2)',changed:'var(--c1)'}[x.change];
  var lk=href(x.link),nm=lk&&x.change!=='removed'?'<a href="'+esc(lk)+'">'+esc(x.name||x.key)+'</a>':esc(x.name||x.key);
  var d=x.change==='changed'?' <code>'+esc(x.field)+'</code>: <span style="color:var(--mute)">'+esc(x.old==null?'none':x.old)+'</span> → <b>'+esc(x.new==null?'none':x.new)+'</b>':'';
  var src=x.url&&/^https?:/.test(x.url)?' <a href="'+esc(x.url)+'" target="_blank" rel="noopener" title="source" style="font-size:12px">source</a>':'';
  return '<div style="padding:5px 0;border-top:1px solid var(--line)"><span class="vchip" style="border-color:'+col+'">'+tag+'</span> <small style="color:var(--mute)">'+esc(x.kind.replace('_',' '))+'</small> '+nm+d+src+' <small style="color:var(--mute);float:right">'+esc(x.at.replace('T',' ').slice(0,16))+'</small></div>'}
function render(el,arg,P){
  P=P||{};var days=+P.days||7,kind=P.kind||'',ch=P.change||'',q=P.q||'';
  el.innerHTML='<div class="empty">Loading…</div>';
  var u='api/changes?days='+days+'&kind='+encodeURIComponent(kind)+'&change='+encodeURIComponent(ch)+'&q='+encodeURIComponent(q);
  return fetch(u).then(function(r){if(!r.ok)throw new Error('api/changes '+r.status);return r.json()}).then(function(D){
    var go=function(o){Z.go('changes','',Object.assign({days:days,kind:kind,change:ch,q:q},o))};
    var h='<section class="panel"><h2 class="h3">What changed <small>between builds of the database · '+D.total.toLocaleString('en-US')+' changes in the period</small></h2>'+
      '<div style="display:flex;gap:8px;flex-wrap:wrap;margin:8px 0"><select id="chd" aria-label="Period" style="width:auto">'+DAYS.map(function(d){return '<option value="'+d[0]+'"'+(d[0]===days?' selected':'')+'>'+d[1]+'</option>'}).join('')+'</select>'+
      '<select id="chc" aria-label="Change type" style="width:auto">'+CH.map(function(d){return '<option value="'+d[0]+'"'+(d[0]===ch?' selected':'')+'>'+d[1]+'</option>'}).join('')+'</select>'+
      '<input id="chq" type="search" placeholder="Filter by name or field" value="'+esc(q)+'" style="flex:1;min-width:160px"></div><div style="margin:6px 0">'+
      KINDS.map(function(k){var n=k[0]?D.kinds[k[0]]||0:D.total;return '<a class="fl vchip" href="'+Z.link('changes','',{days:days,kind:k[0],change:ch,q:q})+'"'+(k[0]===kind?' aria-current="true" style="font-weight:600"':'')+'>'+k[1]+' '+n.toLocaleString('en-US')+'</a> '}).join('')+'</div></section>';
    if(!D.snaps.length)h+='<div class="empty">No snapshot yet. Run <code>.venv/bin/python -I py/changes_api.py snapshot</code> (build.sh and update.sh do it after each build).</div>';
    else{
      var last=D.snaps[0];h+='<p style="font-size:12px;color:var(--mute)">Last snapshot '+esc(last.at.replace('T',' '))+' ('+esc(last.label||'')+')'+(D.snaps.length>1?'':' · this is the baseline, changes appear from the next build')+'.</p>';
      if(!D.items.length)h+='<div class="empty">Nothing changed in this period'+(kind||ch||q?' for these filters':'')+'.</div>';
      else{var by={};D.items.forEach(function(x){var s=x.snap;(by[s]=by[s]||[]).push(x)});
        h+=D.snaps.filter(function(s){return by[s.id]}).map(function(s){var L=by[s.id],sh=L.slice(0,300);
          return '<section class="panel" style="margin-top:10px"><h3 class="h3">Build '+esc(s.at.replace('T',' '))+' <small>'+L.length+' shown</small></h3>'+sh.map(item).join('')+(L.length>300?'<p><small>'+(L.length-300)+' more: narrow the filters or download via the API.</small></p>':'')+'</section>'}).join('')}}
    el.innerHTML=h;
    el.querySelector('#chd').onchange=function(){go({days:this.value})};el.querySelector('#chc').onchange=function(){go({change:this.value})};
    var qi=el.querySelector('#chq');qi.onkeydown=function(e){if(e.key==='Enter')go({q:qi.value})};
  }).catch(function(e){el.innerHTML='<div class="empty">Could not load changes: '+esc(String(e.message||e))+'</div>'})}
Z.view('changes',{title:'Changes',nav:true,render:render});
})();
