import { read, write } from "exact:secrets";

export const grants = "secret.keep token";

export function secretOp(op: string): string {
  if (op === "read") return read("token") ?? "missing";
  if (op === "big") {
    write("token", "x".repeat(73728));
    return "big:73728";
  }
  return "unsupported";
}
