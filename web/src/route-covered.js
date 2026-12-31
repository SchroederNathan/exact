function coveredVisits(){
  const stack=nav.stack,out=/*tabs{*/nav.tabs.flatMap(([tab,rows])=>tab===nav.tab?[]:rows.map(v=>v[0]))/*}else{*/[]/*}tabs*/;
  /*panes{*//*asks{*/const asked=new Map([...r.querySelectorAll('[data-exact-visit][navigationpresentation]')]/*leaving{*/.filter(n=>!isLeaving(n))/*}else{*//*}leaving*/.map(n=>[n.dataset.exactVisit,n.getAttribute('navigationpresentation')]));
  /*}else{*//*}asks*/const kinds=stack.map(([id,name],i)=>{
    /*asks{*/const own=asked.get(String(id));
    if(own==='fullscreen')return own;
    if(own==='modal'||own==='sheet')return 'sheet';
    if(/*split{*/own==='push'/*}else{*/own!==undefined/*}split*/)return 0;
    /*}else{*//*}asks*//*declared{*/const kind=i&&routeRows.find(row=>row.name===name)?.presentation;
    /*split{*/return kind==='modalOnCompact'?routeSplitWidth()<600&&'sheet':kind;
    /*}else{*/return kind==='fullscreen'/*sheets{*/||(kind==='sheet'/*compact{*/||kind==='modalOnCompact'&&routeCompact()/*}else{*//*}compact*/)&&sheetShown.has(stack[i-1][0])/*}else{*//*}sheets*/?kind:0;
    /*}split*//*}else{*/return 0;/*}declared*/
  });
  /*split{*/const {cols}=routeSplitColumns(stack,routeSplitWidth(),routeSplitFold());
  /*}else{*//*}split*//*beside{*/const beside=routeSplitPane?.isConnected&&getComputedStyle(routeSplitPane).visibility!=='hidden'&&routeSplitPane.dataset.exactVisit;
  /*}else{*//*}beside*/const pushed=new Set(),hidden=[];
  let full=false,group=stack.length;
  for(let i=stack.length;i--;){
    while(group>=0&&(group>i||!kinds[group]))group--;
    const place=group<0?/*split{*/cols[i]??0/*}else{*/0/*}split*/:'m'+group;
    if(full/*split{*/||routeSplitNodes.get(stack[i][0])?.hasAttribute('data-route-split-fold-hide')/*}else{*//*}split*/||pushed.has(place)/*beside{*/&&beside!==String(stack[i][0])/*}else{*//*}beside*/)hidden.push(stack[i][0]);
    if(kinds[i]==='fullscreen')full=true;
    else if(!kinds[i])pushed.add(place);
  }
  return out.concat(hidden.reverse());
  /*}else{*/for(let i=0;i<stack.length-1;i++)out.push(stack[i][0]);
  return out;/*}panes*/
}
const coveredEqual=(a,b)=>a.length===b.length&&a.every((id,i)=>id===b[i]);
function coverVisits(){
  let next;
  /*late{*/if(nav!==published/*asking{*//*}else{*/&&(!published||routeSplitFold())/*}asking*/){
    const visits=value=>/*tabs{*/value.tabs.flatMap(tab=>tab[1])/*}else{*/value.stack/*}tabs*/.map(v=>v[0]),open=published?visits(published):[];
    next=visits(nav).filter(id=>!open.includes(id)||$covered.includes(id));
  }else /*}else{*//*}late*/next=coveredVisits();
  if(!coveredEqual(next,$covered))$covered=next;
}
/*late{*/let coverTried;
function coverCheck(){
  const next=coveredVisits(),key=String(next);
  if(coveredEqual(next,$covered))coverTried=undefined;
  else if(!hidden&&key!==coverTried){
    coverTried=key;
    queueMicrotask(()=>turn(()=>{}));
  }
}
/*beside{*/routeSplitMedia.addEventListener('change',coverCheck);/*}else{*//*}beside*//*}else{*//*}late*/
