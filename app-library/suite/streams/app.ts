export function prices(): { amount: number; currency: string } {
  return { amount: 0, currency: "UNSUPPORTED" };
}
export function ticks(): number {
  return 0;
}
export function tableStream(): { id: number; label: string }[] {
  return [];
}
export function bytesStream(): string {
  return "unsupported";
}
export function countTo(id: string): number {
  return id.length;
}
export function silent(): number {
  return 0;
}
