function blurActive(id){
  /*late-field{*/if(id===undefined||r._routeLanded?.node.id===id)r._routeLanded=null;
  /*}else{*//*}late-field*/const node=document.activeElement;
  if(node===document.body||!r.contains(node))return;
  const domId=node.id;
  if(id===undefined||domId===id)node.blur?.();
}
