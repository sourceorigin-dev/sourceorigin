/**
 * The admin dashboard's script. Every page works without it. It exports nothing,
 * and nothing compiles it: auth embeds this file as it is, under a path naming its
 * content, and `tsc` only checks its JSDoc types.
 *
 * A form marked `data-submit-once` posts once: a double click sends nothing more,
 * so a change, or a link or secret shown only once, is not lost to it. A page
 * the browser restores from its back/forward cache may post it again.
 *
 * It runs no passkey ceremony: a page that needs the dashboard's passkey
 * confirmation sends the browser to auth's handoff page, which asks for the
 * passkey on auth's own origin, and back.
 */

/**
 * Wires the dashboard page `document`, as above.
 * @param {Document} document
 * @returns {void}
 */
function wire(document) {
  // A page the browser restores from its back/forward cache posts again.
  window.addEventListener('pageshow', (event) => {
    if (!event.persisted) return;
    for (const form of document.querySelectorAll('form[data-submitted]')) {
      if (form instanceof HTMLFormElement) delete form.dataset.submitted;
    }
  });
  document.addEventListener('submit', (event) => {
    const form = event.target;
    if (!(form instanceof HTMLFormElement) || !form.hasAttribute('data-submit-once')) return;
    if (form.dataset.submitted) event.preventDefault();
    else form.dataset.submitted = 'true';
  });
}

wire(document);
