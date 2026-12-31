export function normalize(draft: string): string {
  const clean = draft.trim();
  if (clean === "bad") {
    const err = new Error("bad note") as Error & { code?: string };
    err.code = "E_REFUSED";
    throw err;
  }
  return "note:" + clean;
}

export function summarize(chosen: string): string {
  return chosen === "" ? "none" : "picked:" + chosen;
}

export function tagNote(note: { id: string; title: string }): { id: string; title: string } {
  return { id: note.id, title: note.title + "-ok" };
}
