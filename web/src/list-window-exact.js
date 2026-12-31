/*shares{*/// The length that `100%` gives an item. An element without layout has none.
function windowPage(node/*across{*/,across/*}else{*//*}across*/){
  const css=getComputedStyle(node),px=name=>parseFloat(css[name])||0;
  const [size,...sides]=/*across{*/across?['width','Left','Right']:/*}else{*//*}across*/['height','Top','Bottom'];
  return parseFloat(css[size])-(css.boxSizing==='border-box'?
    sides.reduce((sum,side)=>sum+px('padding'+side)+px('border'+side+'Width'),0):0);
}
/*}else{*//*}shares*/// Whether the next band gives the items other places.
function windowResized(node,state){
  /*shares{*/if(state.share)state.nextPitch=windowPage(node/*across{*/,state.across/*}else{*//*}across*/)||state.nextPitch;/*}else{*//*}shares*/
  return state.nextPitch/*across{*/+(state.across&&parseFloat(getComputedStyle(node).columnGap)||0)/*}else{*//*}across*/!==state.pitch;
}
// How far the start of an item at rest is from the start of the list.
const windowLead=state=>state.lean*(state.port.clientHeight-state.pitch/*across{*/+state.gap/*}else{*//*}across*/);
// A script can scroll before a band has the new rows and lengths, and past the snap positions near the reader.
function windowScrolls(state,signal){
  const {node,port}=state;
  // One word aligns both axes. Of two, the first is for the block axis.
  state.lean={center:.5,end:1}[/snap-align:(\w+) ?(\w*)/.exec(state.snap)?.slice(1).filter(Boolean).at(/*across{*/state.across?-1:/*}else{*//*}across*/0)]??0;
  /*snaps{*/// A script that writes the offset scrolls as well.
  const top=/*across{*/state.across?'scrollLeft':/*}else{*//*}across*/'scrollTop',offset=Object.getOwnPropertyDescriptor(Element.prototype,top);
  if(state.marks){
    Object.defineProperty(node,top,{configurable:true,get:offset.get,set(to){node.scrollTo({top:+to||0});}});
    signal.addEventListener('abort',()=>{delete node[top];});
  }
  /*}else{*//*}snaps*/for(const name of ['scrollTo','scrollBy'/*snaps{*/,'scroll'/*}else{*//*}snaps*/]){
    node[name]=(...to)=>{
      if(state.next/*holds-end{*/&&!state.staying/*}else{*//*}holds-end*/&&(state.rows!==state.next||windowResized(node,state)))windowBand(node,state);
      /*snaps{*/const goal=/*across{*/state.across?to[0]?.left??(to.length>1?to[0]:undefined):/*}else{*//*}across*/to[0]?.top??to[1];
      if(goal!==undefined&&(state.rows/*holds-end{*/||state.staying/*}else{*//*}holds-end*/)&&state.marks){
        state.to=goal+(name==='scrollBy'?port.scrollTop:0)-(state.inset??0);
        windowMarks(state,state.offset);
      }
      const from=port.scrollTop;
      /*}else{*//*}snaps*/Element.prototype[name].apply(node,to);
      /*snaps{*/// When a turn scrolls twice, WebKit moves by the whole step a frame later, past the page it stopped at. Two writes replace that step.
      const at=port.scrollTop;
      if(at!==from){offset.set.call(port,from);offset.set.call(port,at);}
      state.was=undefined;/*}else{*//*}snaps*/state.offset=port.scrollTop-(state.inset??0);
    };
    signal.addEventListener('abort',()=>{delete node[name];});
  }
  /*snaps{*/node.addEventListener('scrollend',()=>{state.to=undefined;},{signal});/*}else{*//*}snaps*/
}
