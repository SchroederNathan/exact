const $drawings=new Map();
function $paintSymbol(node,source){
  if(node._symbol===source)return;
  if(node._symbol||node.innerHTML!==source){
    const drawn=$drawings.get(source);
    if(drawn)node.replaceChildren(drawn.cloneNode(true));
    else{
      node.innerHTML=source;
      const copy=document.createDocumentFragment();
      copy.append(...node.cloneNode(true).childNodes);
      $drawings.set(source,copy);
    }
  }
  node._symbol=source;
}
