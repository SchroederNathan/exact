// The addresses of the pictures that sources answered. Each is revoked once no resource holds it:
// after a turn that commits, and after its own reply, which can come too late or be refused.
const pictures=new Set();
function dropPictures(){
  if(!pictures.size)return;
  const held=new Set(resources.map(row=>row.value?.[0]));
  for(const src of pictures)if(!held.has(src)){pictures.delete(src);URL.revokeObjectURL(src);/*decoder{*/r._pictures?.forget(src);/*}else{*//*}decoder*/}
}
/*decoder{*/async /*}else{*//*}decoder*/function settlePicture(capability,reply){
  /*decoder{*/if(reply.picture&&reply.kind&&r._pictures){
    const entry=book.get(capability),signal=entry?.controller?.signal;
    if(signal){
      try{
        signal.throwIfAborted();
        const src=reply.picture,{width,height}=await r._pictures.size(src,entry.request.url,signal);
        reply={status:reply.status,picture:src,body:JSON.stringify({src,width,height})};
      }catch(error){
        if(signal.aborted||error?.kind==='Refused')reply.kind='Refused';
        reply.message=String(error?.message??error);
      }
    }
  }/*}else{*//*}decoder*/
  if(reply.picture)pictures.add(reply.picture);
  complete(capability,reply);
  dropPictures();
}
