// In a release build the right-click menu opens only over selected text and over text fields (it
// offers Copy and Paste there); elsewhere WebKit's Reload and Inspect have no place. A development
// build keeps the menu everywhere.
export function allowsContextMenu(target: EventTarget | null, selected: string): boolean {
  if (selected.trim() !== '') return true;
  const el = target instanceof Element ? target : null;
  return el?.closest('input, textarea, [contenteditable=""], [contenteditable="true"]') != null;
}

export function guardContextMenu(doc: Document, dev: boolean): () => void {
  if (dev) return () => {};
  const onMenu = (e: MouseEvent) => {
    if (!allowsContextMenu(e.target, doc.getSelection()?.toString() ?? '')) e.preventDefault();
  };
  doc.addEventListener('contextmenu', onMenu);
  return () => doc.removeEventListener('contextmenu', onMenu);
}
