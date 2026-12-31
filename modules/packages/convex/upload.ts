/** Files in Convex storage. The guide is docs/site/pages/typescript.md, "Send a file to Convex". */
import type { Mutate } from "@exact/convex"
import type { FunctionArgs, FunctionReference } from "convex/server"
import type { GenericId } from "convex/values"
import { fetch } from "exact:http"

/**
 * Sends an app file to the URL that a mutation of the deployment returns. Resolves to its storage
 * ID, for the mutation that keeps it. `type` is the media type, or "" if nobody knows it.
 */
export async function convexUpload<
  M extends FunctionReference<"mutation", "public", any, string>
>(
  client: { mutation: Mutate }, uploadUrl: M, args: FunctionArgs<M>,
  file: { path: string; type: string }
): Promise<GenericId<"_storage">> {
  const url: string = await client.mutation(uploadUrl, args)
  // A page gets the browser's response. An actor gets the whole body.
  const reply: { status: number; body: unknown; text?(): Promise<string> } = await fetch(url, {
    method: "POST",
    headers: file.type ? { "content-type": file.type } : {},
    exactBodyFrom: file.path,
  })
  const text = reply.text
    ? await reply.text()
    : new TextDecoder().decode(reply.body as ArrayBuffer)
  if (reply.status !== 200) {
    throw Error(`Convex refused the file with status ${reply.status}: ${text.slice(0, 200)}`)
  }
  return JSON.parse(text).storageId
}
