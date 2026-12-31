/*deferred{*/async handler(){
  /*early{*/traversing='link';/*}else{*//*}early*/
  try{
    /*literal-region{*/const factory=await regionLoad(name,event.signal);/*}else{*/await regionLoad(routeURL(destination).row.name);
    /*prepares{*/const draft=await regionPrepare(destination,owner,event.signal);/*}else{*//*}prepares*//*}literal-region*/
    event.signal.throwIfAborted();
    /*early{*//*}else{*/traversing='link';/*}early*/
/*}else{*//*tx-split{*/async handler(){
  const seq=++regionNavSeq;
  try{
    await regionLoad(routeURL(destination).row.name);
    event.signal.throwIfAborted();
    if(seq!==regionNavSeq)return;
/*}else{*/handler(){
  /*page-fade{*/routeSlide(()=>{/*}else{*//*}page-fade*//*}tx-split*/traversing='link';
  try{
/*}deferred*/
    /*literal-region{*/regionPrepareView(name,factory,destination)();/*}else{*//*prepares{*/turn(draft.apply);/*}else{*/routeInput(destination,owner);/*}prepares*//*}literal-region*/
    /*back-link{*/if(captured&&published.stack.at(-2)===from)from[opener]=captured;
    /*}else{*//*}back-link*/
  }/*deferred{*/catch(error){regionFallback(event,error);}/*}else{*//*}deferred*/finally{traversing=false;}
/*deferred{*//*}else{*//*tx-split{*/  }catch(error){if(!event.signal.aborted)location.reload();}
/*}else{*//*page-fade{*/},true);/*}else{*//*}page-fade*//*}tx-split*//*}deferred*/}});
