// jsdom has no popover API, and hides every [popover] element that is not open. The tests show
// menus as plain boxes, so their items can be found and clicked. The browser does the real thing.
if (typeof document !== 'undefined') {
  const style = document.createElement('style');
  style.textContent = '[popover] { display: block !important; }';
  document.head.appendChild(style);
}
