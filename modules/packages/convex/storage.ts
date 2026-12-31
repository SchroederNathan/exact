/** A sign-in that the page keeps. The guide is docs/site/pages/typescript.md. */
import type { Kept } from "@exact/convex"

/** The page passes the lifetime of its actor to the module. */
declare const __exactLogin: { signal: AbortSignal }

/**
 * Keeps a refresh token in localStorage. Use a distinct name for each app on the origin.
 *
 * The entry is an identifier, new for each sign-in, and the token. A tab changes it only while it
 * holds the lock of that name, or to sign out after three seconds without the lock or an answer.
 */
export function keptInStorage(name: string): Kept {
  const item = "exact.convex " + name
  const { signal } = __exactLogin
  let page: Parameters<NonNullable<Kept["share"]>>[1]
  // The identifier that this page follows. "" is nobody, or a sign-in that the browser cannot keep.
  let own: string | undefined
  let entering: Promise<unknown> | undefined

  /** An entry that cannot be read counts as this page's own, without a token. */
  function stored(): [id: string, token: string] {
    try {
      const [id, token] = JSON.parse(localStorage.getItem(item) ?? '["",""]')
      return [id, token]
    } catch { return [own ?? "", ""] }
  }

  function save(id: string, token: string) {
    own = id
    try { localStorage.setItem(item, JSON.stringify([id, token])) } catch {
      own = ""
      // The next tab must not find a token that this one has spent.
      try { localStorage.removeItem(item) } catch {}
    }
  }

  function drop(id: string) {
    if (stored()[0] === id) localStorage.removeItem(item)
    if (own === id) own = ""
  }

  /**
   * Gives up the lock when the sign-in or the actor ends, or fails after `ms`. `live` is false from
   * then on.
   */
  async function locked<T>(run: (live: () => boolean) => Promise<T>, ms?: number) {
    let live = true
    let quit!: () => void
    const over = new Promise<undefined>(resolve => {
      quit = () => { live = false; resolve(undefined) }
    })
    signal.addEventListener("abort", quit)
    const turn = async () => live ? Promise.race([run(() => live), over]) : undefined
    const work = page.until((navigator.locks ? navigator.locks.request(item, turn) : turn())
      // The client of an ended actor would take an answer for the end of the session.
      .then(answer => signal.aborted ? new Promise<never>(() => {}) : answer))
    try { return await (ms ? page.within(ms, work) : work) } finally {
      quit()
      signal.removeEventListener("abort", quit)
    }
  }

  /** Follows a sign-in or a sign-out of another tab, or of the client before a reset. */
  function look() {
    const [id] = stored()
    if (entering || id === (own ?? "")) return
    own = ""
    page.end("")
    // The first call can still return what `end` cancelled.
    if (id) void page.resume().then(signedIn => signedIn || page.resume()).catch(() => {})
  }

  return {
    async read() {
      if (entering) return null
      const [id, token] = stored()
      own = id
      return token || null
    },
    // The calls below write under the lock.
    async write() {},
    async remove() {
      const id = own ?? stored()[0]
      if (!id) return
      // The package cancels what waits right after this call.
      await null
      await locked(async () => drop(id), 3000).catch(() => drop(id))
    },
    share(auth, shared) {
      page = shared
      addEventListener("storage", look, { signal })
      addEventListener("pageshow", look, { signal })
      // A reset asks a new client for `account` again, but not for a `resume` that has answered.
      queueMicrotask(look)
      return {
        signIn(mutate, ...login) {
          own = ""
          const run = locked(async live => {
            try { localStorage.removeItem(item) } catch {}
            const answer = await auth.signIn(mutate, ...login)
            if (live() && "refreshToken" in answer) {
              save(crypto.getRandomValues(new Uint32Array(4)).join(), answer.refreshToken)
            }
            return answer
          }, 15_000).finally(() => { if (entering === run) entering = undefined })
          entering = run
          return run as ReturnType<typeof auth.signIn>
        },
        async refresh(mutate, token) {
          const id = own
          return (await locked(async live => {
            if (!id) return auth.refresh(mutate, token)
            const [now, newest] = stored()
            if (now !== id) return look()
            // Another tab's write can arrive after its lock. Convex Auth 2.1 accepts the token that
            // was exchanged last until a newer one is used, and REFRESH_GRACE_MS (5 seconds) keeps
            // such repeats out of its limit.
            const next = await auth.refresh(mutate, newest || token)
            if (!live()) return
            if (stored()[0] !== id) return look()
            if (next) save(id, next.refreshToken)
            return next
          }))!
        },
        async signOut(mutate, token) {
          const id = own
          await locked(async live => {
            const [now, newest] = id ? stored() : []
            await auth.signOut(mutate, now === id && newest || token).catch(() => {})
            if (id && live()) drop(id)
          }, 3000).catch(() => { if (id) drop(id) })
        },
      }
    },
  }
}
