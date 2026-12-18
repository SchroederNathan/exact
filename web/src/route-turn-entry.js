if(!routeBlur.arrival&&(traversing===true||traversing==='link'))
  /*retry-blur{*/return routeReceive(arguments);
if(routeBlur.pending){
  routeBlur.steps.push(()=>turn(...arguments));
  return 'Deferred';
}/*}else{*/return routeReceive(arguments);/*}retry-blur*/
