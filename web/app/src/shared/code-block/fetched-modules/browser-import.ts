// Only callers can establish the URL's provenance: a digest-verified Blob or
// a registered same-origin dev entry. Neither URL exists at bundle time.
export function importBrowserModule(url: string) {
  return import(/* @vite-ignore */ url);
}
