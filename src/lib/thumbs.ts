// Small pictures of a game's images, loaded once and kept.
import { type Ref, ref, watch } from "vue";
import { useBackend } from "./app";

const cache = new Map<string, Promise<string>>();
/** Goes up when pictures changed, so that everything showing one looks again. */
const version = ref(0);

function load(game: string, name: string): Promise<string> {
  const key = `${game}/${name}`;
  let url = cache.get(key);
  if (!url) {
    url = useBackend()
      .readImage(game, name)
      .then((data) => URL.createObjectURL(new Blob([data], { type: "image/png" })))
      .catch(() => "");
    cache.set(key, url);
  }
  return url;
}

export function forgetThumb(game: string, name: string) {
  const key = `${game}/${name}`;
  cache.get(key)?.then((url) => url && URL.revokeObjectURL(url));
  cache.delete(key);
  version.value++;
}

/** The address of an image's picture; empty while loading or when there is none. */
export function useThumb(game: Ref<string>, name: Ref<string>): Ref<string> {
  const url = ref("");
  watch(
    [game, name, version],
    async ([g, n]) => {
      const found = n ? await load(g, n) : "";
      if (g === game.value && n === name.value) url.value = found;
    },
    { immediate: true },
  );
  return url;
}
