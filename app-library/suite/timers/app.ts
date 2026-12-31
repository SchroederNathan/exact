export function waitFor(_ms: number): string {
  return "sync-cannot-sleep";
}

export function raceTimeout(): string {
  return "sync-cannot-timeout";
}

export function checkClock(): string {
  return "sync-only";
}
