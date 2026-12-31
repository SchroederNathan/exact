import { getInfo, getNetwork } from "@exact/device";

export async function probePackages(): Promise<string> {
  const [info, net] = await Promise.all([getInfo(), getNetwork()]);
  return `${info.os}:${info.logicalCpus}:${net.connection}:${net.revision}`;
}

export async function probeRefusal(): Promise<string> {
  try {
    await getNetwork();
    return "unexpected-ok";
  } catch (err: any) {
    return `refused:${err?.code ?? "E_UNAVAILABLE"}`;
  }
}
