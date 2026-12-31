/**
 * An axe pass over auth's pages, signed out and in, the developer console and
 * an app's pages, an error page, and the admin dashboard's pages, an account's settings included:
 * each meets WCAG 2.2 AA as far as axe checks, in the light and the dark theme,
 * and keeps the shape `docs/dev/extending/page.md` gives a page.
 * The dashboard's pages are skipped without `E2E_ADMIN_URL` and
 * `E2E_GRANT_ADMIN`.
 */
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { administrator, needsDashboard, openDashboard, signedUp } from './helpers';

// Each test checks many pages, twice.
test.describe.configure({ timeout: 180_000 });

/** The WCAG levels axe checks against. */
const levels = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

/**
 * What breaks the house style on the page `page` shows, each said with its fix:
 * a paragraph under the page's title, other than an account's line of what
 * identifies it; a card's opening help paragraph, unless it links somewhere,
 * which a tip can't; an icon button without a name and a tip, or with empty
 * ones; a disabled button whose tip says why, which neither the keyboard nor a
 * screen reader reaches; an abbreviation spelt out only in its tip; a text
 * button for a change a row makes with an icon, such as Remove, or, in a card's
 * header, one that adds or edits, such as "Define a scope", outside a dialog,
 * the danger zone, a page's toolbar of actions or a form it submits; and a link back, by ←, which
 * the sidebar and the crumb already make, as `docs/dev/extending/page.md`
 * describes.
 */
async function styleBreaks(page: Page): Promise<string[]> {
  return page.locator('main').evaluate((main) => {
    const said = (element: Element) =>
      `<${element.tagName.toLowerCase()}> “${element.textContent.trim().slice(0, 60)}”`;
    const found = (selector: string, fix: string) =>
      [...main.querySelectorAll(selector)].map((element) => `${said(element)}: ${fix}`);
    const changes = new Set(['add', 'edit', 'rename', 'remove', 'revoke', 'delete']);
    const additions = new Set(['add', 'define', 'register', 'create', 'edit', 'rename']);
    return [
      ...found('.page-head:not(.account) p:not(.lead.mono)', "say it in page_head's tip"),
      ...found(
        '.card > header + p.help:not(:has(a)), .card > header + .body > p.help:first-child:not(:has(a))',
        "say it in an info tip in the card's header"
      ),
      ...found(
        '.icon-button:is(:not([aria-label]), [aria-label=""], :not([data-tip]), [data-tip=""])',
        'name it with aria-label and data-tip'
      ),
      ...found('button:disabled[data-tip]', 'make it a refused_button, which says why'),
      ...found('abbr:not(:has(.visually-hidden))', 'make it an abbreviation, which spells it out'),
      ...[...main.querySelectorAll('button, a.button')]
        .filter(
          (button) =>
            !button.classList.contains('icon-button') &&
            (button.closest('.card > header')
              ? additions.has(button.textContent.trim().split(/\s/)[0].toLowerCase())
              : changes.has(button.textContent.trim().toLowerCase())) &&
            !button.closest(
              'dialog, [role="dialog"], [aria-labelledby="danger-heading"], .toolbar'
            ) &&
            !(
              button instanceof HTMLButtonElement &&
              button.form?.querySelector('input:not([type="hidden"]), select, textarea')
            )
        )
        .map((button) => `${said(button)}: make it an icon button, or a button in its dialog`),
      ...[...main.querySelectorAll('a')]
        .filter((link) => link.textContent.trim().startsWith('←'))
        .map((link) => `${said(link)}: the sidebar and the crumb lead back`)
    ];
  });
}

/**
 * Expects the page `page` shows, named `name`, to break no rule axe checks, in
 * either theme, nor the house style.
 */
async function expectAccessible(page: Page, name: string): Promise<void> {
  expect.soft(await styleBreaks(page), `${name}, house style`).toEqual([]);
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
    const { violations } = await new AxeBuilder({ page }).withTags(levels).analyze();
    const found = violations.map(
      ({ id, nodes }) => `${id}: ${nodes.map(({ target }) => target.join(' ')).join(', ')}`
    );
    expect.soft(found, `${name}, ${colorScheme}`).toEqual([]);
  }
}

test("auth's pages, signed out", async ({ page }) => {
  for (const path of ['/login', '/register', '/recover', '/no-such-page']) {
    await page.goto(path);
    await expectAccessible(page, path);
  }
});

test("auth's pages, signed in", async ({ browser }) => {
  const page = await signedUp(browser, `axe-${Date.now().toString(36)}`);
  for (const path of [
    '/settings',
    '/settings/sign-in',
    '/settings/profile',
    '/settings/emails',
    '/settings/sessions',
    '/settings/apps',
    '/settings/history',
    '/settings/notifications',
    '/settings/data',
    '/developers',
    '/developers/new',
    '/developers/resources',
    '/developers/tokens',
    '/device'
  ]) {
    await page.goto(path);
    await expectAccessible(page, path);
  }
  // An API's page, with a scope and no app yet, which shows each of its lists.
  await page.goto('/developers/resources');
  const api = `https://axe-${Date.now().toString(36)}.test/api`;
  await page.getByRole('button', { name: 'Register an API', exact: true }).click();
  await page.getByLabel('Identifier', { exact: true }).fill(api);
  await page.getByLabel('Name', { exact: true }).fill('Notes API');
  await page.getByRole('button', { name: 'Register API', exact: true }).click();
  await page.getByRole('button', { name: 'Define a scope', exact: true }).click();
  await page.getByLabel('Scope', { exact: true }).fill('notes:read');
  await page.getByLabel('Description', { exact: true }).fill('Read your notes');
  await page.getByRole('button', { name: 'Define scope', exact: true }).click();
  await expect(page.getByText('Your changes were saved.')).toBeVisible();
  await expectAccessible(page, "an API's page");
  // A new app's pages: its overview, insights and settings.
  await page.goto('/developers/new');
  await page.getByLabel('App name', { exact: true }).fill('Axe E2E');
  await page
    .getByRole('textbox', { name: 'Redirect URIs', exact: true })
    .fill('https://axe-e2e.test/callback');
  await page.getByRole('button', { name: 'Register app', exact: true }).click();
  await page.getByRole('link', { name: 'I saved it', exact: true }).click();
  const app = new URL(page.url()).pathname;
  for (const tab of ['', '/insights', '/settings']) {
    await page.goto(`${app}${tab}`);
    await expectAccessible(page, `an app's page${tab}`);
  }
  // The sidebar collapsed, which hides its words.
  await page.goto('/settings');
  await page.getByRole('button', { name: 'Collapse the sidebar', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Expand the sidebar', exact: true })).toBeVisible();
  await expectAccessible(page, '/settings, the sidebar collapsed');
});

test("the dashboard's pages", async ({ browser }) => {
  needsDashboard();
  const handle = `axe-admin-${Date.now().toString(36)}`;
  const admin = await administrator(browser, handle);
  for (const path of [
    '/',
    '/analytics',
    '/users',
    '/users?administrators=true',
    '/invitations',
    '/handles',
    '/clients',
    '/resources',
    '/events',
    '/deliveries',
    '/keys',
    '/audit',
    '/announcements',
    '/alerts',
    '/alerts/previous',
    // The forms of changes no account or client page offers.
    '/invitations/new',
    '/registration-tokens',
    '/registration-tokens/new',
    '/announcements/new',
    '/clients/new',
    '/resources/new',
    '/handles/reserve',
    '/keys/rotate',
    '/no-such-page'
  ]) {
    await openDashboard(admin, path);
    await expectAccessible(admin, path);
  }
  await openDashboard(admin, '/resources/new');
  const api = `https://axe-admin-${Date.now().toString(36)}.test/api`;
  await admin.getByLabel('Identifier', { exact: true }).fill(api);
  await admin.getByLabel('Name', { exact: true }).fill('Accessibility API');
  await admin.getByLabel('Reason').fill('Check resource forms');
  await admin.getByRole('button', { name: 'Register', exact: true }).click();
  const link = admin.getByRole('row').filter({ hasText: api }).getByRole('link');
  await link.click();
  const resource = new URL(admin.url()).pathname;
  for (const suffix of [
    '',
    '/bind',
    '/delegations/add',
    '/scopes/mark-sensitive?scope=notes:read'
  ]) {
    await openDashboard(admin, resource + suffix);
    await expectAccessible(admin, resource + suffix);
  }
  // A trusted app's page, before and after it has an approved origin. The
  // service approves origins on five domains in all, so every run shares one and
  // removes its origin.
  const client = `axe-admin-${Date.now().toString(36)}`;
  const origin = `https://${client}.axe-admin.test`;
  await openDashboard(admin, '/clients/new');
  await admin.getByLabel('Client ID', { exact: true }).fill(client);
  await admin.getByLabel('App name', { exact: true }).fill('Accessibility app');
  await admin
    .getByRole('textbox', { name: 'Redirect URIs', exact: true })
    .fill(`${origin}/callback`);
  await admin.getByRole('switch', { name: 'Trusted', exact: true }).check();
  await admin.getByLabel('Reason').fill('Check an app');
  await admin.getByRole('button', { name: 'Register', exact: true }).click();
  await expect(
    admin.getByRole('heading', { name: 'Your client secret', exact: true })
  ).toBeVisible();
  await openDashboard(admin, `/clients/${client}/overview`);
  await expectAccessible(admin, "an app's page");
  await admin.getByRole('link', { name: 'Add approved origin', exact: true }).click();
  await admin.getByLabel('Origin', { exact: true }).fill(origin);
  await admin.getByLabel('Reason').fill('Check an approved origin');
  await admin.getByRole('button', { name: 'Add', exact: true }).click();
  const remove = admin.getByRole('link', { name: `Remove ${origin}`, exact: true });
  await expect(remove).toBeVisible();
  await expectAccessible(admin, "an app's page with an approved origin");
  await remove.click();
  await admin.getByLabel('Reason').fill('The check is over');
  await admin.getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(admin.getByText('No origin is approved.', { exact: true })).toBeVisible();
  // An announcement's draft.
  await openDashboard(admin, '/announcements/new');
  await admin.getByRole('textbox', { name: /^Subject/ }).fill('Accessibility draft');
  await admin.getByRole('textbox', { name: /^Text/ }).fill('Nothing is sent.');
  await admin.getByRole('button', { name: 'Save draft', exact: true }).click();
  await expect(
    admin.getByRole('heading', { name: 'Accessibility draft', exact: true })
  ).toBeVisible();
  await expectAccessible(admin, 'an announcement draft');
  // An event's page, which its row in the feed opens, then its trace, its
  // spans and log lines: the administrator's own sign-in has one. Its spans
  // reach ClickHouse a few seconds after the request, so the page is reloaded
  // until they show.
  await openDashboard(admin, '/events');
  await admin
    .getByRole('link', { name: 'Signed in to the admin dashboard', exact: true })
    .first()
    .click();
  await expectAccessible(admin, 'an event');
  await admin.getByRole('link', { name: /^[0-9a-f]{32}$/ }).click();
  await expect(admin).toHaveURL(/\/traces\/[0-9a-f]{32}$/);
  const spans = admin.getByRole('list', { name: 'Spans, by when they started' });
  await expect(async () => {
    await admin.reload();
    await expect(spans).toBeVisible({ timeout: 1_000 });
  }).toPass({ timeout: 30_000 });
  await expectAccessible(admin, 'a trace');
  // An account's page, then the pages it links, which an administrator only
  // reads, each headed by the account.
  const user = `axe-user-${Date.now().toString(36)}`;
  await (await signedUp(browser, user)).context().close();
  await openDashboard(admin, `/users?q=${user}`);
  await admin.getByRole('link', { name: `@${user}`, exact: true }).click();
  await expectAccessible(admin, 'an account');
  for (const linked of ['Security history', 'Notifications']) {
    await admin.getByRole('main').getByRole('link', { name: linked, exact: true }).click();
    await expect(
      admin.getByRole('heading', { name: `${user} · ${linked}`, level: 1 })
    ).toBeVisible();
    await expectAccessible(admin, `an account's ${linked}`);
    await admin.goBack();
  }
});
