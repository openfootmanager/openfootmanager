/**
 * Text as the list searches compare it: the frontend's half of the backend's rule
 * (`ofm_core/src/slices/search_text.rs`), for the lists searched here. Case is ignored by Unicode's
 * own mapping, never the game's language, which in Turkish would lowercase the I of "Igor" to ı.
 * The dot İ leaves behind is dropped, ı reads as i, ς as σ and ß as ss; accents still count.
 */
export function foldForSearch(text: string, { ignoreAccents = false } = {}): string {
  const folded = text
    .toLowerCase()
    .replace(/\u0307/g, "")
    .replace(/ı/g, "i")
    .replace(/ς/g, "σ")
    .replace(/ß/g, "ss");
  return ignoreAccents ? folded.normalize("NFD").replace(/[\u0300-\u036f]/g, "") : folded;
}

/** Country, nationality and team pickers also accept unaccented spellings. */
export function foldForPickerSearch(text: string): string {
  return foldForSearch(text, { ignoreAccents: true });
}
