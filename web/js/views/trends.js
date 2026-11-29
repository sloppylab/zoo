/* trends.js: which architecture ideas rise, become standard, fade or get replaced. Route: #/trends?by=half|year&g=<group>&all=1
   Rows = concepts from seeds/arch_concepts.csv (GET /api/concepts), detected with the same matcher as the feature pages (Z.featMatch).
   Columns = release periods. Cell = share of catalog models with a config released in that period that have the feature;
   click a cell for those models, click a name for the feature page. Periods with few models are greyed: their shares are noisy. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var START='2023';           /* earlier periods have too few models with configs */
var FEW=8;                  /* a period with fewer models is shown but not used for the trajectory */
/* value pairs that only restate another row (complements, duplicates) or are the same for every model */
var HIDE={'moe/no':1,'engram/no':1,'ffn/dense':1,'ffn/moe':1,'moe/yes':1,'arch/dense':1,'class/transformer':1,'class/hybrid':1,
  'paradigm/decoder_only':1,'paradigm/encoder_decoder':1,'wfmt/safetensors':1,'block/attention':1,'tie/untied':1};
var TRAJ={rising:['Rising','var(--c2)','Share in the last two periods is well above its earlier share and still growing'],
  standard:['Standard','var(--c1)','In at least half of recent models'],
  fading:['Fading','var(--c4)','Recent share is at most half of its peak'],
  steady:['Steady','var(--mute)','Neither rising nor fading'],
  niche:['Niche','var(--mute)','Never above 15% of models'],
  none:['Not seen','var(--mute)','No model in these periods']};
var ORDER=['rising','standard','fading','steady','niche','none'];

function periodOf(rel,by){
  if(!rel||!/^\d{4}-\d{2}/.test(rel))return null;
  var y=rel.slice(0,4),m=+rel.slice(5,7);
  return by==='year'?y:y+(m<=6?' H1':' H2')}
function range(p,by){   /* f.rel range for the models list */
  var y=p.slice(0,4);
  if(by==='year')return y+'-01..'+y+'-12';
  return p.slice(5)==='H1'?y+'-01..'+y+'-06':y+'-07..'+y+'-12'}
function trajectory(s){   /* s: shares (0..100) of the periods with enough models, oldest first */
  if(!s.length)return 'none';
  var peak=Math.max.apply(null,s);if(peak<2)return 'none';
  var k=Math.min(2,s.length),last=s.slice(-k).reduce(function(a,b){return a+b},0)/k;
  var early=s.slice(0,-k),prior=early.length?early.reduce(function(a,b){return a+b},0)/early.length:0;
  if(last>=50&&!(peak>=70&&last<=peak*0.6))return 'standard';
  if(peak>=15&&last<=peak*0.5)return 'fading';
  if(last>=5&&last>=prior*1.5+3&&s[s.length-1]>=s[s.length-2||0]-2)return 'rising';
  if(peak<15)return 'niche';
  return 'steady'}
function spark(s,col){
  if(s.length<2)return '';
  var W=70,H=18,n=s.length,pts=s.map(function(v,i){return (i*(W-2)/(n-1)+1).toFixed(1)+','+(H-1-(H-2)*v/100).toFixed(1)}).join(' ');
  return '<svg width="'+W+'" height="'+H+'" viewBox="0 0 '+W+' '+H+'" aria-hidden="true"><polyline points="'+pts+'" fill="none" stroke="'+col+'" stroke-width="1.5"/></svg>'}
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
    /* periods */
    var tot={};M.forEach(function(m){var p=periodOf(m.rel,by);if(p&&p>=START)(tot[p]=tot[p]||[]).push(m)});
    var P=Object.keys(tot).sort();
    var good=P.filter(function(p){return tot[p].length>=FEW});
    /* rows */
    var groups={};rows.forEach(function(r){groups[r.group]=(groups[r.group]||0)+1});
    var R=[],KN={};
    function knownFn(facet){
      if(facet in KN)return KN[facet];
      var d=Z.facet.fields[facet],f=null;
      if(d&&d.kind==='cat'){var vs={};M.forEach(function(m){try{d.get(m).forEach(function(v){vs[v]=1})}catch(e){}});
        if(Object.keys(vs).length>=2)f=function(m){try{return d.get(m).length>0}catch(e){return false}}}
      return KN[facet]=f}
    rows.forEach(function(r){
      var key=r.facet+'/'+r.value;if(!all&&HIDE[key])return;if(grp&&r.group!==grp)return;
      var mt=Z.featMatch(r.facet,r.value);if(!mt)return;
      /* denominator: models where this property is known. A category facet with 2+ values (activation, attention, norm...)
         counts only models whose value was detected, so a detector gap is not read as the idea fading. Yes-only facets use all models. */
      var known=knownFn(r.facet),base={};P.forEach(function(p){base[p]=known?tot[p].filter(known):tot[p]});
      var hit={};P.forEach(function(p){hit[p]=base[p].filter(function(m){try{return mt(m)}catch(e){return false}}).length});
      var sh={};P.forEach(function(p){sh[p]=base[p].length?hit[p]/base[p].length*100:0});
      var s=good.map(function(p){return sh[p]});
      var t=trajectory(s),first=null;P.forEach(function(p){if(first==null&&hit[p])first=p});
      R.push({r:r,hit:hit,base:base,sh:sh,s:s,t:t,first:first,last:s.length?s[s.length-1]:0,peak:s.length?Math.max.apply(null,s):0})});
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
