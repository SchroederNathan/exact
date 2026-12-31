let $groups,$previous=[];
function $withSlots(render){
  const outer=$groups;
  $groups=[];
  try{
    const result=render();
    $previous=$groups;
    return result;
  }finally{$groups=outer}
}
function $readSlots(i,read){
  if(!$groups)return read();
  if($groups[i])return $groups[i];
  const values=read(),old=$previous[i];
  return $groups[i]=old&&values.every((v,j)=>Object.is(v,old[j]))?old:values;
}
