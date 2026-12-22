import { type APIRequestContext, expect, test } from '@playwright/test';
import { addPasskeys, authorization, authUrl, signUp } from '../helpers';
import { analyticsQuery, handle, shoot } from './docs';

/** The app the screenshots register. Nothing serves it: they stop at its consent. */
const app = 'https://notes.example';

/**
 * 31 days of sign-ins to `client` and of the tokens it got, the most recent
 * busiest, so its Insights chart them. Each day's count of a step is a multiple
 * of 5, which the noise Insights add then round away, so the image is the same
 * every run.
 */
async function seedInsights(request: APIRequestContext, client: string): Promise<void> {
  // Busier each week, and quieter two days of it.
  const days = `SELECT number + 1 AS ago,
    12 + intDiv(30 - number, 5) + [3, 4, 4, 3, 2, -3, -4][number % 7 + 1] AS base
    FROM numbers(31)`;
  // Insights end on the day two hours ago began, so the 30 days they show are the same all day.
  const noon =
    "toStartOfDay(now() - toIntervalHour(2), 'UTC') - toIntervalDay(ago) + toIntervalHour(12)";
  // Each of `values`, its `counts` times over: a row per step, or per token.
  const rows = (values: string, counts: string) =>
    `arrayJoin(arrayFlatten(arrayMap((value, count) -> arrayResize([value], count, value),
      ${values}, ${counts})))`;
  await analyticsQuery(
    request,
    `INSERT INTO authorization_steps (time, client, step)
    SELECT ${noon}, {client:String}, ${rows(
      "['requested', 'sign_in', 'consent', 'authorized', 'denied']",
      'arrayMap(fives -> fives * 5, [base, intDiv(base * 6, 10), intDiv(base, 2), intDiv(base * 8, 10), intDiv(base, 10)])'
    )} FROM (${days})`,
    { client }
  );
  await analyticsQuery(
    request,
    `INSERT INTO tokens_issued (time, grant_type, client, id_token, refresh_token)
    SELECT ${noon}, ${rows(
      "['authorization_code', 'refresh_token']",
      '[intDiv(base * 8, 10) * 5, base * 9 + (ago * 5) % 7]'
    )} AS grant, {client:String}, grant = 'authorization_code', true FROM (${days})`,
    { client }
  );
}

/**
 * Settings, then registering an app in the developer console, its insights,
 * then its consent page, then the device page approving a device the app signs
 * in with a code, then an API the account registers and the app's consent page
 * for it.
 */
test('accounts and apps', async ({ page, context }) => {
  await addPasskeys(context, page);
  await signUp(page, handle());
  await shoot(page, 'account/settings');

  await page.goto('/developers/tokens');
  await page.getByLabel('Label', { exact: true }).fill('Notes installer');
  await shoot(page, 'apps/registration-tokens');

  await page.goto('/developers/new');
  await page.getByLabel('App name', { exact: true }).fill('Notes');
  await page.getByLabel('No, it runs in the browser or on a device').check();
  await page.getByRole('textbox', { name: 'Redirect URIs', exact: true }).fill(`${app}/callback`);
  await shoot(
    page,
    'apps/new-app',
    page.locator('form').filter({ has: page.getByRole('button', { name: 'Register app' }) })
  );
  await page.getByRole('button', { name: 'Register app', exact: true }).click();
  // Read before `shoot` replaces it with the one the guides show.
  const id = (await page.locator('#client-id').textContent()) ?? '';
  await shoot(page, 'apps/app-overview');

  await seedInsights(page.request, id);
  await page
    .getByRole('navigation', { name: 'App' })
    .getByRole('link', { name: 'Insights' })
    .click();
  await expect(page.getByRole('heading', { name: 'How far sign-ins get' })).toBeVisible();
  await shoot(page, 'apps/app-insights', page.locator('main'));

  await page.goto(authorization(id, `${app}/callback`, 'openid profile email').url);
  await expect(page.getByRole('heading', { name: 'Continue to Notes?' })).toBeVisible();
  await shoot(page, 'apps/consent');

  const settings = `/developers/clients/${id}/settings`;
  await page.goto(settings);
  await page.getByRole('switch', { name: 'Device code', exact: true }).check();
  await page.getByRole('button', { name: 'Save changes', exact: true }).click();
  await expect(page.getByText('Your changes were saved.')).toBeVisible();
  const started = await page.request.post(new URL('/oauth/device_authorization', authUrl).href, {
    form: { client_id: id, scope: 'openid profile' }
  });
  const { verification_uri_complete: link } = (await started.json()) as {
    verification_uri_complete: string;
  };
  await page.goto(link);
  await page.getByRole('button', { name: 'Continue', exact: true }).click();
  await expect(
    page.getByRole('heading', { name: 'Sign in to Notes on your device?' })
  ).toBeVisible();
  await shoot(page, 'apps/device-approval');
  // Signed in, the device's page stays: the test goes on from the console.

  // An API the account registers, with a scope the app may request, then the
  // consent page of the app asking for a token for it.
  const api = `https://${handle('notes')}.example/api`;
  await page.goto('/developers/resources');
  await page.getByRole('button', { name: 'Register an API', exact: true }).click();
  await page.getByLabel('Identifier', { exact: true }).fill(api);
  await page.getByLabel('Name', { exact: true }).fill('Notes API');
  await page.getByRole('button', { name: 'Register API', exact: true }).click();
  for (const [scope, description] of [
    ['notes:read', 'Read your notes'],
    ['notes:write', 'Change your notes']
  ]) {
    await page.getByRole('button', { name: 'Define a scope', exact: true }).click();
    await page.getByLabel('Scope', { exact: true }).fill(scope);
    await page.getByLabel('Description', { exact: true }).fill(description);
    await page.getByRole('button', { name: 'Define scope', exact: true }).click();
    await expect(page.getByText(description, { exact: true })).toBeVisible();
  }
  await page.getByRole('button', { name: 'Give an app access', exact: true }).click();
  await page.getByLabel('Client ID', { exact: true }).fill(id);
  await page.getByLabel('Scopes', { exact: true }).fill('notes:read notes:write');
  await page.getByRole('button', { name: 'Grant access', exact: true }).click();
  await expect(page.getByRole('button', { name: `Revoke the access of ${id}` })).toBeVisible();
  await page.goto(page.url());
  await shoot(page, 'apps/api', page.locator('main'));

  const request = authorization(id, `${app}/callback`, 'openid notes:read notes:write');
  await page.goto(`${request.url}&resource=${encodeURIComponent(api)}`);
  await expect(
    page.getByRole('heading', { name: 'Notes will use Notes API as you' })
  ).toBeVisible();
  await shoot(page, 'apps/api-consent');
});
