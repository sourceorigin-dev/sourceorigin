/**
 * The tips script, which auth's pages and the admin dashboard both load. It
 * exports nothing, and nothing compiles it: auth embeds this file as it is, under
 * a path naming its content, and `tsc` only checks its JSDoc types. Every tip
 * shows without it, as the stylesheet draws it.
 *
 * With it, the page is marked `data-tips`, so the stylesheet lets the pointer
 * rest on a tip without the tip closing. A click on a tip, outside its control,
 * does nothing, so a tip never acts for its control. Escape closes the tips
 * showing, by marking their controls `data-tip-closed`, until neither the
 * pointer nor the focus is on the control.
 */

const root = document.documentElement;
root.dataset.tips = '';

/**
 * Lets the tip of the control `event` leaves show again, once neither the
 * pointer nor the focus is on the control.
 * @param {Event} event
 */
const reopen = (event) => {
  const control = event.target;
  if (
    control instanceof Element &&
    control.hasAttribute('data-tip-closed') &&
    !control.matches(':hover, :focus')
  )
    control.removeAttribute('data-tip-closed');
};

document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape') return;
  for (const control of document.querySelectorAll('[data-tip]:hover, [data-tip]:focus-visible'))
    control.setAttribute('data-tip-closed', '');
});
document.addEventListener('pointerleave', reopen, true);
document.addEventListener('focusout', reopen);
document.addEventListener(
  'click',
  (event) => {
    if (event.detail === 0 || !(event.target instanceof Element)) return;
    const control = event.target.closest('[data-tip]');
    if (!control) return;
    const box = control.getBoundingClientRect();
    const inside =
      event.clientX >= box.left &&
      event.clientX <= box.right &&
      event.clientY >= box.top &&
      event.clientY <= box.bottom;
    if (inside) return;
    event.preventDefault();
    event.stopImmediatePropagation();
  },
  true
);
