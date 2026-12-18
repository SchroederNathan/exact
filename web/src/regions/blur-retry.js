let regionScope,regionVisit={};
function turn(...a){
  const before=regionVisit,o=routeTop();
  const v=regionTurn(...a),p=v==='CommitRefused'&&turn.error?.regionPending;
  if(!routeBlur.field&&v==='Accepted'&&routeTop()!==o&&regionVisit===before)regionVisit={};
  if(routeBlur.field&&(p||v==='Accepted'))routeBlur.steps.push(()=>turn(...a));
  if(!p)return v;
  if(routeBlur.field){routeBlur.pending={regionPending:p,again:routeBlur.steps};return v;}
  const slot=traversing?'arrival':'action',token=Symbol();
  regionVisit={...regionVisit,[slot]:{token,a,again:turn.error.again??routeBlur.retry,href:location.href,tr:traversing}};
  delete turn.error.again;
  regionWait(p,slot,token);
  return 'Deferred';
}
function regionWait(p,slot,token){
  function resume(loaded){
    if(regionVisit[slot]?.token!==token)return;
    const {a,again,href,tr}=regionVisit[slot];
    delete regionVisit[slot];
    if(href!==location.href||!loaded&&!(tr&&again))return;
    routeBlur.retry=loaded?again:[];
    if(tr)traversing=tr;
    try{if(turn(...a)==='Deferred')return}finally{routeBlur.retry=null;if(tr)traversing=false}
    if(tr===true&&historyEntry().key===routeBlur.restore)routeRestore();
  }
  p.then(()=>resume(true),e=>{resume(false);console.error(e)});
}
if(globalThis.navigation)globalThis.navigation.addEventListener('currententrychange',e=>{
  if(e.navigationType)regionVisit={};
},true);
else addEventListener('popstate',()=>{regionVisit={}},true);
addEventListener('pagehide',({persisted})=>{
  const resume=persisted&&!!regionVisit.arrival;
  regionVisit={};
  if(resume)addEventListener('pageshow',event=>{
    if(event.persisted)routeBlur.receive({navigationType:'traverse'});
  },{once:true});
});
