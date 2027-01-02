// End the old sends, even if the login that their handlers must see is not saved yet. A refused
// turn does not bring them back.
function $fenceSends() {
  for (const /*kept{*/[index, m]/*}else{*/m/*}kept*/ of mutations/*kept{*/.entries()/*}else{*//*}kept*/) {
    /*kept{*/if (keptMutationRows[m.base ?? index]) continue;
    /*}else{*//*}kept*/// A mounted component keeps its own slot until it leaves.
    /*owners{*/if (m.retired === undefined) /*}else{*//*}owners*/m.value = null;
    /*handlers{*/// An answer ends here. A failure of an earlier reset keeps its turn.
    if (m.completed) m.completed = m.completed.filter(reply => reply?.[0]);
    if (!m.completed?.length) /*}else{*//*}handlers*/m.due = Infinity;
    m.fenced = [...m.fenced ?? [], ...m.active/*queues{*/, ...m.waiting ?? []/*}else{*//*}queues*/];
    m.active = [];
    /*queues{*/m.waiting = [];
    m.next = Infinity;
    m.stalled = null;
  /*}else{*//*}queues*/}
  release();
}

// Each of those sends fails once, in the turn that takes the new login or in a reset of this tab.
function $failSends() {
  /*refresh{*/const refresh = [];
  /*}else{*//*}refresh*/for (const /*refresh{*/[index, m]/*}else{*/m/*}refresh*/ of mutations/*refresh{*/.entries()/*}else{*//*}refresh*/) {
    const sends = m.fenced ?? [];
    m.fenced = null;
    /*refresh{*/if (sends.length && m.refresh.length) refresh.push(index);
    /*}else{*//*}refresh*/for (const entry of sends) {
      /*owners{*/if (!observed(m, entry)) continue;
      /*}else{*//*}owners*//*shares{*/// A share sheet has no failure to report.
      if (entry.source === /*share*/) continue;
      /*}else{*//*}shares*/const code = typeof entry.source !== 'number' ? 'error' : entry.capability ? 'unknown' : 'offline';
      const failure = [code, 'Login changed', ''];
      /*queues{*/if (conclude(m, entry.number)) /*}else{*//*}queues*/m.failure = failure;
      /*handlers{*/recordReply(m, failure/*keys{*/, entry.key/*}else{*//*}keys*/);/*}else{*//*}handlers*/
    }
  }
  /*refresh{*/refresh.forEach(reconcile);
/*}else{*//*}refresh*/}
