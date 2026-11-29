/* trends.js: which architecture ideas rise, become standard, fade or get replaced. Route: #/trends?by=half|year&g=<group>&all=1
   Rows = concepts from seeds/arch_concepts.csv (GET /api/concepts), detected with the same matcher as the feature pages (Z.featMatch).
   Columns = release periods. Cell = share of catalog models with a config released in that period that have the feature;
   click a cell for those models, click a name for the feature page. Periods with few models are greyed: their shares are noisy. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var A=Z.adopt,FEW=A.FEW,TRAJ=A.TRAJ,ORDER=A.ORDER,range=A.range,spark=A.spark;
function cell(v,n,few,href,tip){
  if(!n)return '<td class="num" style="color:var(--mute)">·</td>';
  var a=Math.min(1,v/100)*0.85;
  return '<td class="num" style="padding:0"><a href="'+esc(href)+'" title="'+esc(tip)+'" style="display:block;padding:4px 6px;text-decoration:none;color:inherit;'+
    'background:color-mix(in srgb, var(--c1) '+Math.round(a*100)+'%, transparent);'+(few?'opacity:.45;':'')+'">'+(v>=0.5?Math.round(v)+'%':(v>0?'<1%':'0'))+'</a></td>'}

function render(el,arg,params){
  params=params||{};
  var by=params.by==='year'?'year':'half',grp=params.g||'',all=params.all==='1',sort=params.sort||'traj';
  return Promise.all([Z.data.catalog(),Z.featConcepts()]).then(function(a){
    var M=a[0].models.filter(function(m){return m.params&&m.params.length}),rows=a[1];
    var PD=A.build(M,rows,by,{all:all,grp:grp}),tot=PD.tot,P=PD.P,R=PD.R,groups={};
    rows.forEach(function(r){groups[r.group]=(groups[r.group]||0)+1});
    if(sort==='recent')R.sort(function(x,y){return y.last-x.last});
    else if(sort==='name')R.sort(function(x,y){return x.r.title.localeCompare(y.r.title)});
    else R.sort(function(x,y){return ORDER.indexOf(x.t)-ORDER.indexOf(y.t)||y.last-x.last});
    /* controls */
    function q(o){var p={by:by,g:grp,all:all?'1':'',sort:sort};for(var k in o)p[k]=o[k];for(var k2 in p)if(!p[k2]||(k2==='by'&&p[k2]==='half')||(k2==='sort'&&p[k2]==='traj'))delete p[k2];return Z.link('trends','',p)}
    function chip(on,href,t){return '<a class="chip" href="'+esc(href)+'" aria-pressed="'+on+'" style="text-decoration:none">'+t+'</a>'}
    var cnt={};R.forEach(function(x){cnt[x.t]=(cnt[x.t]||0)+1});
    var h='<div class="dh"><div><h2>Trends <small style="font-weight:400;color:var(--mute)">which architecture ideas rise, become standard, fade or get replaced</small></h2>'+
      '<div class="sub"><span>'+R.length+' ideas</span><span>'+M.length+' models with a config, by release date</span>'+
      ORDER.filter(function(k){return cnt[k]}).map(function(k){return '<span style="color:'+TRAJ[k][1]+'">'+cnt[k]+' '+TRAJ[k][0].toLowerCase()+'</span>'}).join('')+'</div></div></div>';
    h+='<section class="panel" style="margin-top:10px;display:flex;flex-direction:column;gap:8px">'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:70px">Period</b>'+chip(by==='half',q({by:'half'}),'Half-year')+chip(by==='year',q({by:'year'}),'Year')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:70px">Group</b>'+chip(!grp,q({g:''}),'All')+Object.keys(groups).sort().map(function(g){return chip(grp===g,q({g:g}),esc(g)+' <small>'+groups[g]+'</small>')}).join('')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:70px">Sort</b>'+chip(sort==='traj',q({sort:'traj'}),'Trajectory')+chip(sort==='recent',q({sort:'recent'}),'Recent share')+chip(sort==='name',q({sort:'name'}),'Name')+
      chip(all,q({all:all?'':'1'}),all?'Showing complements':'Show complements and constants')+'</div></section>';
    var canon=A.canon(PD),fad=A.fading(PD),lp=PD.good[PD.good.length-1];
    function li(x,fade){var r=x.r;return '<a class="fl vchip" href="'+esc(Z.featLink(r.facet,r.value))+'" title="'+esc(r.summary||r.title)+'">'+esc(r.title)+' <small>'+(fade?A.pct(x.peak)+' to '+A.pct(x.last):A.pct(x.sh[lp]))+'</small></a>'}
    h+='<section class="panel" style="margin-top:10px"><h3 class="h3">Modern canon <small>ideas in at least half of the open models released in '+esc(lp||'the last period')+'</small></h3><div class="chips">'+(canon.length?canon.map(function(x){return li(x)}).join(''):'<span class="empty">None yet.</span>')+'</div>'+
      '<h3 class="h3" style="margin-top:10px">Fading <small>recent share at most half of the peak (peak to latest)</small></h3><div class="chips">'+(fad.length?fad.map(function(x){return li(x,1)}).join(''):'<span class="empty">None.</span>')+'</div></section>';
    h+='<h3 class="h3" style="margin:14px 0 0">Succession <small>how one idea replaced another, by family; click a segment for those models</small></h3>'+A.succession(M,by);
    /* table */
    var head='<tr><th>Idea</th><th>Group</th><th>Trajectory</th><th>Shape</th>'+P.map(function(p){var few=tot[p].length<FEW;return '<th class="r" title="'+tot[p].length+' models released'+(few?' (too few: greyed, not used for the trajectory)':'')+'"'+(few?' style="color:var(--mute)"':'')+'>'+esc(p)+'<br><small style="font-weight:400">'+tot[p].length+'</small></th>'}).join('')+'</tr>';
    var body=R.map(function(x){
      var T=TRAJ[x.t],r=x.r;
      return '<tr><td><a href="'+esc(Z.featLink(r.facet,r.value))+'" title="'+esc(r.summary||r.title)+'">'+esc(r.title)+'</a>'+(r.year?' <small style="color:var(--mute)">'+esc(r.year)+'</small>':'')+'</td>'+
        '<td><small>'+esc(r.group)+'</small></td>'+
        '<td><span title="'+esc(T[2])+'" style="color:'+T[1]+';font-weight:600;font-size:12px">'+T[0]+'</span></td>'+
        '<td>'+spark(x.s,T[1])+'</td>'+
        P.map(function(p){var n=tot[p].length,few=n<FEW,o={};
          o['f.'+r.facet]=Z.facet.raw?Z.facet.raw(r.facet,r.value):r.value;o['f.rel']=range(p,by);
          var link=Z.link('models','',o);
          return cell(x.sh[p],x.base[p].length,few,link,r.title+', '+p+': '+x.hit[p]+' of '+x.base[p].length+' models'+(x.base[p].length<n?' where '+Z.facet.label(r.facet).toLowerCase()+' is known ('+n+' released)':' released')+(few?' (few models: noisy)':''))}).join('')+'</tr>'}).join('');
    h+='<section class="panel" style="margin-top:10px"><div class="tw"><table><thead>'+head+'</thead><tbody>'+body+'</tbody></table></div>'+
      '<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">Cell = share of models released in that period that have the idea, among models where that property is known (hover a cell for the counts); click it for those models. '+
      'Periods with fewer than '+FEW+' models are greyed and not used for the trajectory. The sample is the registry\'s models (mostly open models that publish configs), not the whole field. '+
      'Ideas the configs cannot show (data, training, alignment) need the paper graph and are not here yet.</p></section>';
    el.innerHTML=h;
  })}
Z.view('trends',{title:'Trends',group:'models',render:render});
})();
