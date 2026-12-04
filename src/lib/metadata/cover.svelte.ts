import { store } from "../state.svelte";
import { mimeFor } from "../util";

/**
 * The cover image at the path the getter returns, as an object URL the page can show. Re-reads when the
 * path changes, or when the book's images change (store.externalVersion). Call it while a component is set up.
 */
export function coverImage(getPath: () => string | null): { readonly url: string | null } {
  let url = $state<string | null>(null);

  $effect(() => {
    const path = getPath();
    void store.externalVersion;
    if (!path) {
      url = null;
      return;
    }
    let cancelled = false;
    let objectUrl: string | null = null;
    store
      .readBytes(path)
      .then((bytes) => {
        if (cancelled) return;
        objectUrl = URL.createObjectURL(new Blob([bytes as BlobPart], { type: mimeFor(path) }));
        url = objectUrl;
      })
      .catch(() => (url = null));
    return () => {
      cancelled = true;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  });

  return {
    get url() {
      return url;
    },
  };
}
