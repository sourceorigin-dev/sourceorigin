/**
 * The admin dashboard, on an origin of its own: signing in through auth's handoff
 * page, confirming changes with a passkey, and what administrators change from it,
 * on accounts, rights, invitations, clients, origins, signing keys and handles,
 * an announcement drafted, sent and read in the recipient's inbox, and a
 * message previewed, sent and read in its owner's. Every passkey prompt is on
 * auth's own page: the dashboard runs no ceremony. Skipped without
 * `E2E_ADMIN_URL` and `E2E_GRANT_ADMIN`; the tests that read email also need
 * `E2E_MAIL_URL`.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';
import {
  addPasskeys,
  addSecondPasskey,
  adminUrl,
  administrator,
  authUrl,
  confirmThroughAuth,
  mailed,
  mailedAll,
  mailUrl,
  needsDashboard,
  needsMail,
  scrollsSideways,
  signedUp,
  signUp,
  openDashboard,
  viewports,
  withPasskeys
} from './helpers';

/** Runs against a deployment with the dashboard, as CI's and previews have. */
needsDashboard();

/** Opens the dashboard's page of the account `handle`. */
async function openAccount(admin: Page, handle: string): Promise<void> {
  await openDashboard(admin, `/users?q=${handle}`);
  await admin.getByRole('link', { name: `@${handle}`, exact: true }).click();
}

/**
 * The reason field of the row open on an account's page. The page's dialogs,
 * closed, each hold one too, so only the one shown is meant.
 */
function reason(admin: Page): Locator {
  return admin.getByLabel('Reason, shown to the owner in their history').filter({ visible: true });
}

/** Adds `address` to the account signed in on `page`, confirmed with its emailed link. */
async function addAddress(page: Page, address: string): Promise<void> {
  await page.goto('/settings/emails');
  await page.getByRole('button', { name: 'Add an address', exact: true }).click();
  await page.getByLabel('Email address', { exact: true }).fill(address);
  await page.getByRole('button', { name: 'Send a confirmation link', exact: true }).click();
  await expect(
    page.getByText('We sent a confirmation link. Open it to confirm the address.')
  ).toBeVisible();
  await page.goto(await mailed(address, /https?:\/\/\S+\/settings\/emails\/verify#token=\S+/));
  await page.getByRole('button', { name: 'Confirm this address', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Address confirmed' })).toBeVisible();
}

/** The entry of the security history on `page` saying `change`, made by an administrator for `reason`. */
function entry(page: Page, change: string, reason: string) {
  return page
    .getByRole('listitem')
    .filter({ hasText: change })
    .filter({ hasText: `By a SourceOrigin administrator: “${reason}”` })
    .first();
}

/**
 * The top bar at every size: the crumb, the search box, the alerts and inbox
 * shortcuts and the avatar each keep their own room. The search box has run under
 * the avatar on tablets before, as its input refused to shrink with the form, and
 * the bell's count over the avatar's ring.
 */
test("the dashboard's top bar fits every window size", async ({ browser }) => {
  const admin = await administrator(browser, `bar-${Date.now().toString(36)}`);
  await openDashboard(admin, '/users');
  const bar = admin.locator('.topbar');
  const parts = {
    crumb: bar.locator('.crumb'),
    search: bar.locator('.search-box'),
    alerts: bar.getByRole('link', { name: /^Alerts/ }),
    inbox: bar.getByRole('link', { name: /^Notifications/ }),
    avatar: bar.getByRole('link', { name: 'Your account', exact: true })
  };
  for (const viewport of viewports) {
    await admin.setViewportSize(viewport);
    expect(await scrollsSideways(admin), viewport.name).toBe(false);
    const boxes = await Promise.all(
      Object.entries(parts).map(async ([name, part]) => {
        const box = await part.boundingBox();
        if (!box) throw new Error(`${viewport.name}: the ${name} is not shown`);
        return { name, ...box };
      })
    );
    for (const [i, a] of boxes.entries()) {
      for (const b of boxes.slice(i + 1)) {
        const crosses =
          a.x < b.x + b.width &&
          b.x < a.x + a.width &&
          a.y < b.y + b.height &&
          b.y < a.y + a.height;
        expect(crosses, `${viewport.name}: ${a.name} crosses ${b.name}`).toBe(false);
      }
    }
  }
});

/**
 * Analytics, whose wide tables scroll in their cards, and Users, which repeats
 * what was searched for, fit a phone. Analytics lists the slowest pages first,
 * so a report of the longest load, of a page with a long route, makes its table
 * wide. A report reaches ClickHouse a few seconds later, so Analytics is
 * reloaded until it rates that page.
 */
test('Analytics and a long search on Users fit a phone', async ({ browser }) => {
  const admin = await administrator(browser, `wide-${Date.now().toString(36)}`);
  const report = await admin.request.post(`${authUrl}/telemetry/page`, {
    data: { path: '/developers/clients/long/insights', lcp: 60_000, cls: 0 },
    headers: { origin: authUrl, 'x-sourceorigin-csrf': '1' }
  });
  expect(report.status()).toBe(204);
  await admin.setViewportSize({ width: 320, height: 568 });
  await openDashboard(admin, `/users?q=${'x'.repeat(80)}`);
  expect(await scrollsSideways(admin), 'Users').toBe(false);
  const row = admin.getByRole('row').filter({ hasText: '/developers/clients/{id}/insights' });
  await expect(async () => {
    await openDashboard(admin, '/analytics');
    await expect(row.getByRole('cell', { name: /^Poor:/ })).toBeVisible({ timeout: 500 });
  }).toPass({ timeout: 30_000 });
  expect(await scrollsSideways(admin), 'Analytics').toBe(false);
});

/**
 * The top bar's search finds the dashboard's pages at once, and the accounts
 * the server finds as the administrator types; granting rights lists the
 * accounts its search finds without a press of its button.
 */
test('the dashboard finds accounts as the administrator types', async ({ browser }) => {
  const suffix = Date.now().toString(36);
  const admin = await administrator(browser, `finder-${suffix}`);
  const handle = `found-${suffix}`;
  await signedUp(browser, handle);
  await openDashboard(admin, '/');
  const search = admin.getByRole('combobox', { name: 'Search pages, accounts and clients' });
  const results = admin.getByRole('listbox', { name: 'Results' });
  await search.fill('keys');
  await expect(results.locator('[aria-selected="true"]')).toContainText('Signing keys');
  await search.fill(`@${handle}`);
  const account = results.getByRole('option', { name: new RegExp(`^@${handle}`) });
  await expect(account).toBeVisible();
  await account.click();
  await expect(admin).toHaveURL(/\/users\/[0-9a-f-]{36}$/);
  await expect(admin.locator('.page-head').getByText(`@${handle}`, { exact: true })).toBeVisible();
});

test('an administrator disables a user from the dashboard, and the user is signed out', async ({
  browser
}) => {
  const suffix = Date.now().toString(36);
  const admin = await administrator(browser, `admin-${suffix}`);
  const user = await signedUp(browser, `user-${suffix}`);

  // Auth's handoff page tells a non-administrator so, and hands nothing off.
  await user.goto(`${adminUrl}/users`);
  await expect(user.getByRole('heading', { name: 'This account has no access' })).toBeVisible();
  await expect(user.getByRole('table')).toHaveCount(0);

  // Signing in to the dashboard asks for the administrator's passkey on auth's
  // handoff page, which confirms the dashboard for its first changes too. The
  // dashboard offers each change in a dialog on the page itself, which the
  // browser opens and closes with no script.
  await openAccount(admin, `user-${suffix}`);
  await admin.getByRole('button', { name: 'Disable', exact: true }).click();
  const disable = admin.getByRole('dialog', { name: 'Disable this account' });
  await disable.getByLabel('Reason').fill('Browser test');
  await disable.getByRole('button', { name: 'Disable', exact: true }).click();
  await expect(admin.getByText('Disabled', { exact: true })).toBeVisible();
  await expect(admin.getByText('No active session.')).toBeVisible();

  // Cancelling leaves the account as it is; confirming enables it.
  await admin.getByRole('button', { name: 'Enable', exact: true }).click();
  const dialog = admin.getByRole('dialog', { name: 'Enable this account' });
  await expect(dialog).toBeVisible();
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(dialog).toBeHidden();
  await expect(admin.getByText('Disabled', { exact: true })).toBeVisible();
  // The dashboard's script lets a change's form post once: a second click, once
  // the first has posted, is cancelled.
  await admin.getByRole('button', { name: 'Enable', exact: true }).click();
  await dialog.getByLabel('Reason').fill('Browser test');
  const again = await dialog
    .getByRole('button', { name: 'Enable', exact: true })
    .evaluate((button: HTMLButtonElement) => {
      button.click();
      const second = new SubmitEvent('submit', {
        bubbles: true,
        cancelable: true,
        submitter: button
      });
      button.form?.dispatchEvent(second);
      return second.defaultPrevented;
    });
  expect(again, 'the second submit is cancelled').toBe(true);
  await expect(admin.getByText('Active', { exact: true })).toBeVisible();

  await user.goto('/settings');
  await expect(user.getByRole('link', { name: 'Sign in', exact: true })).toBeVisible();
  await expect(user.getByText(`@user-${suffix}`, { exact: true })).toHaveCount(0);

  // The dashboard sends no referrer, so its sign-out form posts with `Origin: null`.
  // Signing out of the dashboard keeps the Origin Account session, but signing in
  // again still asks for the passkey.
  await admin.getByRole('button', { name: 'Sign out', exact: true }).click();
  await expect(admin.getByRole('heading', { name: 'Signed out of the dashboard' })).toBeVisible();
  await admin.getByRole('link', { name: 'Sign in again', exact: true }).click();
  await confirmThroughAuth(admin);
  await expect(admin.getByRole('heading', { name: 'Overview', exact: true })).toBeVisible();

  // Signed out of their Origin Account too, the administrator signs in with a passkey on auth,
  // whose sign-in form then goes on through the handoff to the dashboard.
  await admin.getByRole('button', { name: 'Sign out', exact: true }).click();
  await admin.getByRole('link', { name: 'Sign out of your Origin Account', exact: true }).click();
  await expect(admin.getByRole('heading', { name: 'Ready to sign out?' })).toBeVisible();
  await admin.getByRole('button', { name: 'Sign out', exact: true }).click();
  await admin.goto(`${adminUrl}/users`);
  await admin.getByRole('button', { name: 'Sign in with a passkey', exact: true }).click();
  await confirmThroughAuth(admin);
  await expect(admin.getByRole('heading', { name: /^Users/ })).toBeVisible();
});

test("an administrator's views of an account are listed only when shown", async ({ browser }) => {
  const suffix = Date.now().toString(36);
  const admin = await administrator(browser, `admin-${suffix}`);
  await signedUp(browser, `user-${suffix}`);
  await openAccount(admin, `user-${suffix}`);
  await admin.getByRole('link', { name: 'All events', exact: true }).click();
  const viewed = admin.getByText('Account details viewed');
  const created = admin.getByText('Account created with a passkey');

  await expect(created).toBeVisible();
  await expect(viewed).toHaveCount(0);
  // An event's row opens its page, which names its kind.
  await created.click();
  await expect(
    admin.getByRole('heading', { name: 'Account created with a passkey', exact: true })
  ).toBeVisible();
  await expect(admin.getByText('account_created', { exact: true })).toBeVisible();
  await admin.goBack();
  // The switch is a link, so it applies at once, keeping the account filter, which
  // the form then keeps it through.
  const views = admin.getByRole('switch', { name: 'Show views', exact: true });
  await views.click();
  await expect(viewed).toBeVisible();
  await expect(created).toBeVisible();
  await admin.getByRole('button', { name: 'Filter', exact: true }).click();
  await expect(viewed).toBeVisible();
  await views.click();
  await expect(viewed).toHaveCount(0);
  await expect(created).toBeVisible();
});

test('rights granted from the dashboard open it, until revoked', async ({ browser }) => {
  const suffix = Date.now().toString(36);
  const admin = await administrator(browser, `granter-${suffix}`);
  const user = await signedUp(browser, `grantee-${suffix}`);

  // Rights are granted from the account's page, in a dialog that asks why.
  const rights = (change: 'Grant' | 'Revoke') =>
    admin.getByRole('button', { name: `${change} administrator rights`, exact: true });
  await openAccount(admin, `grantee-${suffix}`);
  await rights('Grant').click();
  const grant = admin.getByRole('dialog', { name: 'Grant administrator rights' });
  await grant.getByLabel('Reason').fill('Browser test');
  await grant.getByRole('button', { name: 'Grant', exact: true }).click();
  await expect(rights('Revoke')).toBeVisible();
  // The Users page lists the administrators alone under its filter, which keeps
  // the search.
  const listed = (handle: string) => admin.getByRole('link', { name: `@${handle}`, exact: true });
  await openDashboard(admin, `/users?q=-${suffix}`);
  await admin.getByRole('link', { name: 'Administrators', exact: true }).click();
  await expect(admin).toHaveURL(new RegExp(`[?&]q=-${suffix}`));
  await expect(listed(`grantee-${suffix}`)).toBeVisible();
  // Nobody changes their own rights.
  await listed(`granter-${suffix}`).click();
  await expect(rights('Revoke')).toBeDisabled();
  await openDashboard(user, '/users');
  await expect(user.getByRole('heading', { name: /^Users/ })).toBeVisible();

  await openAccount(admin, `grantee-${suffix}`);
  await rights('Revoke').click();
  const revoke = admin.getByRole('dialog', { name: 'Revoke administrator rights' });
  await revoke.getByLabel('Reason').fill('Browser test');
  await revoke.getByRole('button', { name: 'Revoke', exact: true }).click();
  await expect(rights('Grant')).toBeVisible();
  await openDashboard(admin, `/users?q=-${suffix}&administrators=true`);
  await expect(listed(`granter-${suffix}`)).toBeVisible();
  await expect(listed(`grantee-${suffix}`)).toHaveCount(0);
  // The account keeps its Origin Account session, but its dashboard session ended with
  // its rights, and it no longer reaches the dashboard.
  await user.goto(`${adminUrl}/users`);
  await expect(user.getByRole('heading', { name: 'This account has no access' })).toBeVisible();
});

/**
 * Opens the dashboard's invitation form as `admin`, and invites someone for a day,
 * mailing `email` the link if given.
 */
async function invite(admin: Page, email?: string): Promise<void> {
  await admin.goto(`${adminUrl}/invitations`);
  await admin.getByRole('link', { name: 'Invite someone', exact: true }).click();
  if (email) await admin.getByLabel('Email address').fill(email);
  await admin.getByLabel('Valid for').fill('1d');
  await admin.getByLabel('Reason').fill('Browser test');
  await admin.getByRole('button', { name: 'Invite', exact: true }).click();
}

test('an invitation from the dashboard signs one person up, and a revoked one nobody', async ({
  browser
}) => {
  const suffix = Date.now().toString(36);
  const admin = await administrator(browser, `inviter-${suffix}`);
  /** Creates an invitation to pass on, and answers its link. */
  const link = async () => {
    await invite(admin);
    await expect(admin.getByRole('heading', { name: 'Invitation created' })).toBeVisible();
    return (await admin.locator('#invitation-link').textContent()) ?? '';
  };
  /**
   * Whether `link`'s invitation can no longer be used, as its sign-up page says,
   * whether or not signup needs one.
   */
  const refused = async (link: string) => {
    const page = await withPasskeys(browser);
    await page.goto(link);
    await expect(page.getByText('This invitation has expired or was used already')).toBeVisible();
  };
  await openDashboard(admin, '/invitations/new');
  const first = await link();
  expect(new URL(first).origin).toBe(authUrl);
  // The link shows once, on a page reached by `GET`: reloading it shows the form
  // again, and creates nothing.
  await admin.reload();
  await expect(admin.getByRole('heading', { name: 'Invitation created' })).toHaveCount(0);
  await expect(admin.getByLabel('Valid for')).toBeVisible();

  // The link signs one account up, once, whether or not signup needs one.
  await signUp(await withPasskeys(browser), `invited-${suffix}`, 'Passkey', first);
  await refused(first);

  // A revoked link signs nobody up. The open invitation is the only one with a
  // button: the redeemed one has none.
  const second = await link();
  await admin.getByRole('link', { name: 'Done', exact: true }).click();
  // Invitations list newest first.
  await admin.getByRole('row').nth(1).getByRole('button', { name: 'Revoke', exact: true }).click();
  const revokeInvitation = admin.getByRole('dialog', { name: 'Revoke this invitation' });
  await revokeInvitation.getByLabel('Reason').fill('Browser test');
  await revokeInvitation.getByRole('button', { name: 'Revoke', exact: true }).click();
  await expect(admin).toHaveURL(`${adminUrl}/invitations`);
  await expect(admin.getByRole('row').nth(1)).toContainText('Revoked');
  await refused(second);
});

test('a mailed invitation starts its account with the address, verified', async ({ browser }) => {
  needsMail();
  const suffix = Date.now().toString(36);
  const address = `invited-${suffix}@e2e.test`;
  const admin = await administrator(browser, `mailer-${suffix}`);
  await openDashboard(admin, '/invitations/new');
  await invite(admin, address);
  // Nobody but its recipient sees a mailed link.
  await expect(admin.getByRole('heading', { name: 'Invitation sent' })).toBeVisible();
  await expect(admin.locator('#invitation-link')).toHaveCount(0);

  // The list names its recipient, and sends it again, with the same link.
  const invitation = /https?:\/\/\S+\/register\?invitation=[\w-]+/;
  const link = await mailed(address, invitation);
  await admin.getByRole('link', { name: 'Done', exact: true }).click();
  const row = admin.getByRole('row').nth(1);
  await expect(row).toContainText(address);
  await row.getByRole('button', { name: 'Resend', exact: true }).click();
  const resend = admin.getByRole('dialog', { name: 'Send this invitation again' });
  await resend.getByLabel('Reason').fill('Browser test');
  await resend.getByRole('button', { name: 'Resend', exact: true }).click();
  await expect(admin).toHaveURL(`${adminUrl}/invitations`);
  expect(await mailedAll(address, invitation, 2)).toEqual([link, link]);

  const page = await withPasskeys(browser);
  await page.goto(link);
  await expect(page.getByText(address)).toBeVisible();
  await signUp(page, `mailed-${suffix}`, 'Passkey', link);
  await page.goto('/settings/emails');
  const listed = page.getByRole('listitem').filter({ hasText: address });
  // Only a confirmed address can be primary.
  await expect(listed).toContainText('Primary');
  await expect(listed).not.toContainText('Waiting for confirmation');
});

test("an administrator changes an account's passkeys and addresses, and its owner sees why", async ({
  browser
}) => {
  needsMail();
  const suffix = Date.now().toString(36);
  const handle = `behalf-${suffix}`;
  const [first, second] = [`first-${suffix}@e2e.test`, `second-${suffix}@e2e.test`];
  const admin = await administrator(browser, `support-${suffix}`);

  // The owner adds two addresses, each confirmed from its emailed link, and a
  // second passkey.
  const context = await browser.newContext();
  const owner = await context.newPage();
  const { cdp, authenticatorId } = await addPasskeys(context, owner);
  await signUp(owner, handle, 'First passkey');
  await addAddress(owner, first);
  await addAddress(owner, second);
  const lost = await addSecondPasskey(owner, cdp, authenticatorId, 'Second passkey');

  // Every change is made from its row of the account's page, and asks why.
  await openAccount(admin, handle);
  await admin.getByRole('button', { name: 'Rename Second passkey', exact: true }).click();
  await admin.getByLabel('Passkey name', { exact: true }).fill('Lost passkey');
  await reason(admin).fill('Named for the owner');
  await admin.getByRole('button', { name: 'Save name', exact: true }).click();
  await admin.getByRole('button', { name: 'Remove Lost passkey', exact: true }).click();
  await reason(admin).fill('Reported lost');
  await admin.getByRole('button', { name: 'Confirm removal', exact: true }).click();
  await expect(admin.getByRole('heading', { name: 'Passkeys 1', exact: true })).toBeVisible();

  // Making an address primary opens its row, which asks why.
  await admin.getByRole('button', { name: `Make primary ${second}`, exact: true }).click();
  await reason(admin).fill('Asked by the owner');
  await admin.getByRole('button', { name: 'Make primary', exact: true }).click();
  await admin.getByRole('button', { name: `Remove ${first}`, exact: true }).click();
  await reason(admin).fill('Mailbox closed');
  await admin.getByRole('button', { name: 'Confirm removal', exact: true }).click();
  await expect(admin.getByText(first)).toHaveCount(0);

  // Removing a passkey signed the owner out. They sign in with the one left.
  await owner.goto('/settings/sign-in');
  await expect(owner.getByRole('heading', { name: 'Sign in to see your settings' })).toBeVisible();
  await cdp.send('WebAuthn.removeVirtualAuthenticator', { authenticatorId: lost });
  await cdp.send('WebAuthn.setAutomaticPresenceSimulation', { authenticatorId, enabled: true });
  await owner.getByRole('link', { name: 'Sign in', exact: true }).click();
  await owner.getByRole('button', { name: 'Sign in with a passkey', exact: true }).click();

  // The owner's settings show the changes, and their history who made them, and why.
  await expect(owner).toHaveURL('/settings/sign-in');
  await expect(owner.getByRole('heading', { name: 'Passkeys 1', exact: true })).toBeVisible();
  await owner.goto('/settings/emails');
  await expect(owner.getByText(first)).toHaveCount(0);
  await expect(owner.getByRole('listitem').filter({ hasText: second })).toContainText('Primary');
  await owner.goto('/settings/history');
  for (const [change, reason] of [
    ['Passkey renamed', 'Named for the owner'],
    ['Passkey removed', 'Reported lost'],
    [`Primary email address changed to ${second}`, 'Asked by the owner'],
    ['Email address removed', 'Mailbox closed']
  ]) {
    await expect(entry(owner, change, reason)).toBeVisible();
  }
});

test('a handle support renames signs in at once, while the owner waits a month', async ({
  browser
}) => {
  const suffix = Date.now().toString(36);
  const admin = await administrator(browser, `renamer-${suffix}`);
  const owner = await signedUp(browser, `old-${suffix}`);
  // A new owner may correct the handle chosen at signup at once.
  await owner.goto('/settings/profile');
  await expect(owner.getByRole('button', { name: 'Change handle', exact: true })).toBeEnabled();

  // Support renames it without waiting, such as a handle that impersonates another.
  await openAccount(admin, `old-${suffix}`);
  await admin.getByRole('link', { name: 'Change handle', exact: true }).click();
  await admin.getByLabel('New handle').fill(`new-${suffix}`);
  await admin.getByLabel('Reason, shown to the owner in their history').fill('Impersonation');
  await admin.getByRole('button', { name: 'Change handle', exact: true }).click();
  // It lands on the account's page, whose Handle row shows the new one.
  await expect(
    admin.getByRole('definition').getByText(`@new-${suffix}`, { exact: true })
  ).toBeVisible();

  await owner.reload();
  await expect(
    owner.getByRole('definition').getByText(`@new-${suffix}`, { exact: true })
  ).toBeVisible();
  // After any change, the owner waits 30 days for the next.
  const change = owner.getByRole('button', { name: 'Change handle', exact: true });
  await expect(change).toBeDisabled();
  // Its tip says when.
  await expect(change).toHaveAttribute('data-tip', /You can change it again on/);
  await owner.goto('/settings/history');
  await expect(entry(owner, 'Handle changed', 'Impersonation')).toBeVisible();

  // The old handle signs nobody in; the new one does.
  await owner.context().clearCookies();
  await owner.goto('/login');
  await owner.getByRole('button', { name: 'Use a handle instead', exact: true }).click();
  const field = owner.getByLabel('Handle', { exact: true });
  const signIn = owner.getByRole('button', { name: 'Sign in with a passkey', exact: true });
  await field.fill(`old-${suffix}`);
  await signIn.click();
  await expect(owner.locator('form[data-passkey-sign-in]').getByRole('alert')).toHaveText(
    'No active account has this handle.'
  );
  await field.fill(`new-${suffix}`);
  await signIn.click();
  await expect(owner).toHaveURL('/settings');
});

/**
 * An announcement's journey: a draft saved without a confirmation, then edited
 * to a small group found and added on its form, sent from the editor while the
 * sign-in's confirmation lasts, and read in the recipient's inbox, its
 * paragraphs kept, and, with a mail catcher, their mailbox.
 */
test('an announcement is drafted, sent to a group found on its form, and read', async ({
  browser
}) => {
  const suffix = Date.now().toString(36);
  const handle = `reader-${suffix}`;
  const address = `${handle}@e2e.test`;
  const admin = await administrator(browser, `announcer-${suffix}`);
  const reader = await signedUp(browser, handle);
  // Its email goes to a verified primary address.
  if (mailUrl) await addAddress(reader, address);
  const subject = `Maintenance ${suffix}`;

  // Saving a draft needs no confirmation; to everyone, it has no accounts to find.
  await openDashboard(admin, '/announcements/new');
  await admin.getByRole('textbox', { name: /^Subject/ }).fill(subject);
  await admin
    .getByRole('textbox', { name: /^Text/ })
    .fill('Sign-in pauses tonight.\n\nNothing else changes.');
  await expect(admin.getByRole('searchbox', { name: 'Find accounts' })).toBeHidden();
  await admin.getByRole('button', { name: 'Save draft', exact: true }).click();
  await expect(admin.getByRole('heading', { name: subject, exact: true })).toBeVisible();
  await expect(
    admin.locator('.email-preview').getByText('Sign-in pauses tonight.', { exact: true })
  ).toBeVisible();

  // Its editor finds the reader and adds them, then sends it.
  await admin.getByRole('link', { name: 'Edit', exact: true }).click();
  await admin.getByRole('radio', { name: 'These accounts', exact: true }).check();
  await admin.getByRole('searchbox', { name: 'Find accounts' }).fill(handle);
  await admin.getByRole('button', { name: 'Find', exact: true }).click();
  await admin.getByRole('button', { name: `Add @${handle}`, exact: true }).click();
  await expect(admin.getByRole('textbox', { name: /^Accounts/ })).toHaveValue(handle);
  // Signing in confirmed the dashboard for five minutes, so it sends at once.
  await admin.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(admin.getByRole('term').filter({ hasText: /^Sent$/ })).toBeVisible();

  if (mailUrl) {
    await mailed(address, /Sign-in pauses tonight\./);
  }
  await reader.goto('/settings/notifications');
  await reader.getByRole('link', { name: subject, exact: true }).click();
  const announcement = reader.getByRole('article', { name: subject });
  await expect(announcement.getByText('Nothing else changes.', { exact: true })).toBeVisible();
});

/**
 * A message's journey: written on the account's page, previewed as the email it
 * becomes, which carries its text through hidden fields, sent with the
 * dashboard's passkey confirmation, and read in the owner's inbox, its
 * paragraphs kept.
 */
test('a message is previewed, sent, and read in its owner inbox', async ({ browser }) => {
  const suffix = Date.now().toString(36);
  const handle = `owner-${suffix}`;
  const admin = await administrator(browser, `messenger-${suffix}`);
  const owner = await signedUp(browser, handle);
  const subject = `About your account ${suffix}`;

  await openAccount(admin, handle);
  await admin.getByRole('link', { name: 'Send a message', exact: true }).click();
  await admin.getByRole('textbox', { name: /^Subject/ }).fill(subject);
  await admin
    .getByRole('textbox', { name: /^Text/ })
    .fill('Support needs a word with you.\n\nReply to support@sourceorigin.dev.');
  await admin.getByRole('button', { name: 'Preview the email', exact: true }).click();
  await expect(
    admin.locator('.email-preview').getByText('Support needs a word with you.', { exact: true })
  ).toBeVisible();

  // A dashboard confirmed in the last minutes, as signing in to it is, sends at
  // once, and goes back to the account's page.
  await admin.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(admin).toHaveURL(/\/users\/[0-9a-f-]+$/);

  await owner.goto('/settings/notifications');
  await owner.getByRole('link', { name: subject, exact: true }).click();
  const message = owner.getByRole('article', { name: subject });
  await expect(message.getByText('Support needs a word with you.', { exact: true })).toBeVisible();
  await expect(
    message.getByText('Reply to support@sourceorigin.dev.', { exact: true })
  ).toBeVisible();
});
