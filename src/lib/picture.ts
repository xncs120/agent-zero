import { onBeforeUnmount, ref } from "vue";

/** A PNG from the backend, shown through a temporary link that is cleaned up by itself. */
export function usePicture() {
  const url = ref("");
  const width = ref(0);
  const height = ref(0);
  let turn = 0;

  async function load(data: Promise<ArrayBuffer>) {
    const mine = ++turn;
    const next = URL.createObjectURL(new Blob([await data], { type: "image/png" }));
    const img = new Image();
    img.src = next;
    try {
      await img.decode();
    } catch {
      URL.revokeObjectURL(next);
      throw "The picture can't be shown.";
    }
    // A newer picture was asked for while this one was loading.
    if (mine !== turn) return URL.revokeObjectURL(next);
    if (url.value) URL.revokeObjectURL(url.value);
    [url.value, width.value, height.value] = [next, img.naturalWidth, img.naturalHeight];
  }
  function clear() {
    turn++;
    if (url.value) URL.revokeObjectURL(url.value);
    [url.value, width.value, height.value] = ["", 0, 0];
  }
  onBeforeUnmount(clear);
  return { url, width, height, load, clear };
}

/** Copies text, also where the modern clipboard is not available. Returns whether it worked. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    document.body.append(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  }
}
