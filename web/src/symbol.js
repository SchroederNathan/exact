function $symbolSource(value/*tint*/){
  if(Object.hasOwn($symbols,value))return $symbols[value];/*file*/
  return /^symbol:/.test(value)?['0 0 1 1','']:$image(value);
}
function $symbolRow(row,tinted){
  const old=row.attrs,{src,alt}=old;
  if(!Array.isArray(src)){
    if(tinted)throw Error('tint-color needs a portable symbol');
    row.attrs={loading:old.fetchpriority==='high'?'eager':'lazy',decoding:'async',...old};
    return row;
  }
  row.tag='svg';
  row.ns='http://www.w3.org/2000/svg';/*methods*/
  row.key='svg:'+row.key;
  const out=row.attrs={viewBox:src[0],width:'1em',height:'1em',role:'img',/*size*//*mask*/};
  for(const k in old)if(k!=='src'&&k!=='alt'&&Object.hasOwn(old,k))out[k]=old[k];
  if(alt!=null){
    out['aria-label']=alt;
    if(!old.role&&out['aria-hidden']==null)out['aria-hidden']=alt==='';
  }
  out['data-symbol']=/*ink*/src[1];
  return row;
}
