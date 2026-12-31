// The answers that this page starts from can be from before a `reset` during its load.
let $reset=routeAfRead()?.g,$started=false;
if($reset>performance.timeOrigin)$reset=null;
function $hearReset(){
  const now=routeAfRead()?.g;
  if(!$started||!now||now===$reset)return;
  $reset=now;
  // The event of a saved state can come later, or never to a page from the back/forward cache.
  if(typeof persistChange==='function')for(const [,key]of PERSIST_SLOTS){
    const newValue=localStorage.getItem(key);
    // An imported value is saved under its own key until it changes.
    if(newValue!==null||!localStorage.getItem(key+':import'))persistChange({storageArea:localStorage,key,newValue});
  }
  turn($dropRows);
  if(typeof keptAsked==='object')for(const row of resources)keptAsked.delete(row.active?.request);
}
addEventListener('storage',({key})=>{if(key===routeAfKey)$hearReset();});
addEventListener('pageshow',({persisted})=>{if(persisted)$hearReset();});
