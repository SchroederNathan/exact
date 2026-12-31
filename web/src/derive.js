const deriveCache=/*journal{*/cacheTrack(new Map())/*}else{*/new Map()/*}journal*/;
/*groups{*/function shareFields(a,b,depth){
  if(a===b)return b;
  let end=a.length,j=b.length,same=end===j,out,rows;
  if(!same)while(end&&j&&cacheEqual(a[end-1],b[j-1])){
    end--;
    j--;
    if(a[end]!==b[j])(out??=b.slice())[j]=a[end];
  }
  for(let i=0;i<Math.min(end,j);i++){
    const x=a[i],y=b[i];
    if(Object.is(x,y))continue;
    let prior=x;
    if(depth===2&&a.length>1&&a.length===b.length&&x[0]!==y[0]&&(typeof y[0]==='number'||typeof y[0]==='string')){
      if(!rows){
        rows=new Map();
        for(const row of a)rows.set(row[0],row);
      }
      prior=rows.get(y[0])??x;
    }
    const nested=depth===2||depth===1&&Array.isArray(x)&&Array.isArray(y)&&Array.isArray(y[0]);
    const value=nested?shareFields(prior,y,depth-1):cacheEqual(x,y)?x:y;
    if(!Object.is(value,x)){
      // An unchanged prefix of fresh records is what each child would compare again.
      if(!depth&&!out)return b;
      same=false;
    }
    if(!Object.is(value,y))(out??=b.slice())[i]=value;
  }
  return same?a:out??b;
}
/*}else{*//*}groups*/function derived(key,inputs,compute/*group_arg{*/,groups/*}else{*//*}group_arg*//*steps{*/,run/*}else{*//*}steps*/){const old=deriveCache.get(key);/*scoped{*/scopeUse(key);/*}else{*//*}scoped*/if(old&&cacheEqual(old.inputs,inputs))/*steps{*/{
  if(run)run.steps=old.steps;
  old.inputs=inputs;
  return old.value;
}/*}else{*/return old.inputs=inputs,old.value;/*}steps*/const next=/*steps{*/run?run(compute):/*}else{*//*}steps*/compute(),value=/*groups{*/groups&&old?shareFields(old.value,next,2):/*}else{*//*}groups*/old&&cacheEqual(old.value,next)?old.value:next;deriveCache.set(key,{inputs,value/*steps{*/,steps:run?.steps/*}else{*//*}steps*/});return value;}
