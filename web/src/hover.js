if(!r._hover)addEventListener('pageshow',restoreHover);
const hover=r._hover??={active:new Set(),queue:new Map(),removed:[]};
let retiredHover;
function retireHover(node,owner){
  if(hover.active.has(node))(retiredHover??=[]).push({node,owns:owner?.()});
}
function releaseHover(){
  if(!retiredHover?.length)return;
  /* Retirement visits parents first. Pointer leaves run inside out. */
  for(const sample of retiredHover.reverse()){
    hover.active.delete(sample.node);
    hover.queue.delete(sample.node);
    hover.removed.push(sample);
  }
  retiredHover=undefined;
  hoverFrame();
}
function restoreHover(event){
  if(!event.persisted)return;
  if(hover.pending!==undefined)cancelAnimationFrame(hover.pending);
  flushHover(true);
}
function hoverFrame(){
  hover.pending??=requestAnimationFrame(()=>flushHover(false));
}
function flushHover(reset){
  const {active,queue,removed}=hover;
  hover.pending=undefined;
  if(reset||!r.isConnected){
    queue.clear();
    for(const node of [...active].reverse())removed.push({node});
    active.clear();
  }
  if(removed.length){
    for(const {node,owns} of removed.splice(0)){
      if(r.isConnected&&(!owns||owns()))node._hoverRun({type:'pointerleave',target:node,stopPropagation(){}});
    }
  }else{
    const batch=[...queue];
    queue.clear();
    for(const [node,event] of batch){
      if(node._retired||!r.contains(node))continue;
      const old=active.has(node);
      if(event.type==='pointerenter')active.add(node);
      else active.delete(node);
      const result=node._hoverRun(event);
      if(result==='CommitRefused'||result==='Dropped'||result==='OwnerGone'){
        if(old)active.add(node);
        else active.delete(node);
      }
    }
  }
  if(removed.length||queue.size)hoverFrame();
}
function attachHover(node,row){
  if(!node._hoverRun){
    node.addEventListener(row.event[0],queueHover);
    node.addEventListener('pointerleave',queueHover);
  }
  node._hoverRun=row.press;
}
function queueHover(event){
  const node=event.currentTarget;
  const {active,queue}=hover;
  if(node._retired||!r.contains(node)||event.pointerType==='touch'&&(event.type!=='pointerleave'||!active.has(node)))return;
  const enter=event.type==='pointerenter';
  if(enter===active.has(node))return queue.delete(node);
  queue.set(node,event);
  hoverFrame();
}
