// Enhance real details links; native navigation remains the no-script fallback.
document.addEventListener("click", (event) => {
  const link = event.target instanceof Element && event.target.closest("a[data-plugin-dialog]");
  if (!link || event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  const dialog = document.getElementById(link.dataset.pluginDialog);
  if (!(dialog instanceof HTMLDialogElement) || typeof dialog.showModal !== "function") return;
  event.preventDefault();
  if (!dialog.open) dialog.showModal();
});
