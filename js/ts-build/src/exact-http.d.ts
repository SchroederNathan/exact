// The HTTP capability an action's operation may use under the app's `net.fetch` grants.
declare module "exact:http" {
  /** Sends one request and returns the response text. Refused outside a declared operation or a granted origin. */
  export function fetch(url: string, method?: string, body?: string): string;
}
