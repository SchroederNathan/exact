// A field can take back the `reset` of the turn around it, and then a visit from before it is still
// there.
let $didReset=false,$resetNext=0/*rows{*//*blur{*/,$dropped=null/*}else{*//*}blur*//*}else{*//*}rows*/;
const $ended=()=>$didReset&&!(nav.tabs?.flatMap(([,stack])=>stack)??nav.stack).some(([id])=>id<$resetNext);
/*rows{*/// The answers in this tab can be the last person's, so each resource starts again.
function $resetRows(/*blur{*/saved/*}else{*//*}blur*/){
  if($ended()){
    /*blur{*/// The turn around this one has done it.
    if($dropped)return;
    $dropped=saved.resources;
    /*}else{*//*}blur*/$dropRows();
  }/*blur{*/else if($dropped){
    resources.splice(0,resources.length,...$dropped.map(/*copy*/));
    /*pages{*/for(const row of resources)if(row.pageLimit)pageRestore(row);
    /*}else{*//*}pages*/$dropped=null;
  }/*}else{*//*}blur*/
}
/*}else{*//*}rows*/function $resetEnd(){
  $didReset=false;
  $resetNext=nav.next;
  /*rows{*//*blur{*/$dropped=null;
/*}else{*//*}blur*//*}else{*//*}rows*/}
