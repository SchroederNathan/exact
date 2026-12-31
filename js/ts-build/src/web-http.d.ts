declare module "exact:http" {
  /** Sends a stored file or a half-open byte range through the browser. */
  export function fetch(url: string, options: {
    method: string;
    headers?: Record<string, string>;
    exactBodyFrom: string | { path: string; start?: number; end?: number };
  }): Promise<Response>;
  /**
   * The bytes of the pending `exactBodyFrom` that have gone out, or `undefined` while none is
   * sent. A file for the page's own origin adds to `total` alone.
   */
  export function uploadProgress(): { readonly loaded: number; readonly total: number } | undefined;
}
