let regionScope,regionVisit;
function turn(...a){
  const token=regionVisit?.token,o=routeTop();
  const v=regionTurn(...a),p=v==='CommitRefused'&&turn.error?.regionPending;
  if(!routeBlur.field&&v==='Accepted'&&routeTop()!==o&&regionVisit?.token===token)regionVisit=null;
  if(routeBlur.field&&(p||v==='Accepted'))routeBlur.steps.push(()=>turn(...a));
  if(!p)return v;
  if(routeBlur.field){routeBlur.pending={regionPending:p,again:routeBlur.steps};return v;}
  regionVisit={token:Symbol(),a,again:turn.error.again,href:location.href,tr:traversing};
  delete turn.error.again;
  regionWait(p,regionVisit.token);
  return 'Deferred';
}
function regionWait(p,token){
  function resume(loaded){
    if(regionVisit?.token!==token)return;
    const {a,again,href,tr}=regionVisit;
    regionVisit=null;
    if(href!==location.href||!loaded&&!(tr&&again))return;
    routeBlur.retry=loaded?again:[];
    if(tr)traversing=tr;
    try{if(turn(...a)==='Deferred')return}finally{routeBlur.retry=null;if(tr)traversing=false}
    if(tr===true&&historyEntry().key===routeBlur.restore)routeRestore();
  }
  p.then(()=>resume(true),e=>{resume(false);console.error(e)});
}
if(globalThis.navigation)globalThis.navigation.addEventListener('currententrychange',e=>{
  if(e.navigationType)regionVisit=null;
},true);
else addEventListener('popstate',()=>{regionVisit=null},true);
addEventListener('pagehide',()=>{regionVisit=null});
