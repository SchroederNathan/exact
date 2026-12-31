// A strip counts from its first item. In a right-to-left direction that item is at the right edge,
// and `scrollLeft` counts down from 0 (https://drafts.csswg.org/cssom-view/#dom-element-scrollleft).
function windowTurn(state){
  const {node}=state,turn=getComputedStyle(node).direction==='rtl'?-1:1;
  if(turn===state.turn)return;
  state.turn=turn;
  [state.edge,state.far]=turn<0?['right','left']:['left','right'];
  if(!state.rows)return;
  // The browser kept the physical offset or clamped it. The item at the start edge stays there.
  state.a=null;
  state.was=undefined;
  if(state.padded)state.inset=parseFloat(getComputedStyle(node).paddingInlineStart)||0;
  /*snaps{*/if(state.marks)windowMarks(state,state.offset);/*}else{*//*}snaps*/
  Element.prototype.scrollTo.call(node,{left:turn*(state.offset+(state.inset??0)),behavior:'instant'});
  /*holds-end{*/
  // A reader who stays at the end goes to the end in the new direction.
  if(state.hold){state.seenAt=state.port.scrollTop;state.seenEnd=undefined;}
  /*}else{*//*}holds-end*/
}
// This empty element is as wide as the list from left to right, and has no width from right to left.
// So its observer hears a change of direction before the page is painted.
function windowTurns(state,signal){
  const {node}=state,side=document.createElement('div');
  windowTurn(state);
  side.ariaHidden='true';
  side.style.cssText='position:absolute;top:0;height:0;visibility:hidden;inset-inline-start:0;right:0';
  node.append(side);
  // A script can scroll before that, by an offset in the new direction.
  for(const name of ['scrollTo','scrollBy']){
    const scroll=node[name];
    node[name]=(...to)=>{windowTurn(state);scroll.apply(node,to);};
    signal.addEventListener('abort',()=>{delete node[name];});
  }
  const observer=new ResizeObserver(()=>{if(state.rows)windowBand(node,state);});
  observer.observe(side);
  signal.addEventListener('abort',()=>{observer.disconnect();side.remove();});
}
function windowTo({across,turn},port,{at,behavior}){
  port.scrollTo({[across?'left':'top']:turn*at,behavior});
}
