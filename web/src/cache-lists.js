/*lists{*/let listPairs;
function equalLists(a,b){
  if(a.length<8||a.length!==b.length)return shapeSameInputs(a,b);
  const last=listPairs?.get(a);
  if(last&&last===listPairs.get(b))return last.equal;
  const pair={equal:shapeSameInputs(a,b)};
  (listPairs??=new WeakMap()).set(a,pair).set(b,pair);
  return pair.equal;
}
/*}else{*//*}lists*/const cacheEqual=(a,b)=>Object.is(a,b)||(Array.isArray(a)&&Array.isArray(b)&&/*lists{*/equalLists/*}else{*/shapeSameInputs/*}lists*/(a,b));
