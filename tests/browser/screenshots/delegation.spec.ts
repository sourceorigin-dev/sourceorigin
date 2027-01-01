import { expect, test, type Page } from '@playwright/test';
import { addPasskeys, authorization, signedUp, signUp } from '../helpers';
import { handle, shoot } from './docs';

/** The app the screenshots register. Nothing serves it: they stop at its consent. */
const app = 'https://reviews.example';

/** Registers the API `name` at `identifier`, with `scopes` and their descriptions. */
async function registerApi(
  page: Page,
  identifier: string,
  name: string,
  scopes: [string, string][]
): Promise<void> {
  await page.goto('/developers/resources');
  await page.getByRole('button', { name: 'Register an API', exact: true }).click();
  await page.getByLabel('Identifier', { exact: true }).fill(identifier);
  await page.getByLabel('Name', { exact: true }).fill(name);
  await page.getByRole('button', { name: 'Register API', exact: true }).click();
  for (const [scope, description] of scopes) {
    await page.getByRole('button', { name: 'Define a scope', exact: true }).click();
    await page.getByLabel('Scope', { exact: true }).fill(scope);
    await page.getByLabel('Description', { exact: true }).fill(description);
    await page.getByRole('button', { name: 'Define scope', exact: true }).click();
    await expect(page.getByText(description, { exact: true })).toBeVisible();
  }
}

/**
 * The guide to calling another API for a user: an API with its API client set,
 * another account's API offering it a delegation, which the first API's owner
 * accepts, then the consent page of an app using the first API, which says what
 * the delegation lets it do.
 */
test('calling another API for a user', async ({ page, context, browser }) => {
  await addPasskeys(context, page);
  await signUp(page, handle());

  await page.goto('/developers/new');
  await page.getByLabel('App name', { exact: true }).fill('Reviews');
  await page.getByLabel('No, it runs in the browser or on a device').check();
  await page.getByRole('textbox', { name: 'Redirect URIs', exact: true }).fill(`${app}/callback`);
  await page.getByRole('button', { name: 'Register app', exact: true }).click();
  const appId = (await page.locator('#client-id').textContent()) ?? '';

  await page.goto('/developers/new');
  await page.getByLabel('App name', { exact: true }).fill('Reviews API server');
  await page.getByLabel('Yes, a web app with a backend').check();
  await page
    .getByRole('textbox', { name: 'Redirect URIs', exact: true })
    .fill(`${app}/api/callback`);
  await page.getByRole('button', { name: 'Register app', exact: true }).click();
  const overview =
    (await page.getByRole('link', { name: 'I saved it', exact: true }).getAttribute('href')) ?? '';
  const serverId = overview.split('/').at(-1) ?? '';
  await page.goto(`${overview}/settings`);
  await page.getByRole('switch', { name: 'Token exchange', exact: true }).check();
  await page.getByRole('button', { name: 'Save changes', exact: true }).click();
  await expect(page.getByText('Your changes were saved.')).toBeVisible();

  const reviews = `https://${handle('reviews')}.example/api`;
  await registerApi(page, reviews, 'Reviews API', [['reviews:submit', 'Submit reviews for you']]);
  await page.getByRole('button', { name: 'Give an app access', exact: true }).click();
  await page.getByLabel('Client ID', { exact: true }).fill(appId);
  await page.getByLabel('Scopes', { exact: true }).fill('reviews:submit');
  await page.getByRole('button', { name: 'Grant access', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Revoke the access of Reviews' })).toBeVisible();
  await page.getByRole('button', { name: 'Set the API client', exact: true }).click();
  await page.getByLabel('API client ID', { exact: true }).fill(serverId);
  await page.getByRole('button', { name: 'Save API client', exact: true }).click();
  await expect(page.getByRole('link', { name: 'Reviews API server', exact: true })).toBeVisible();

  const reviewsPage = page.url();
  const bob = await signedUp(browser, handle('bob'));
  const statements = `https://${handle('statements')}.example/api`;
  await registerApi(bob, statements, 'Statements API', [
    ['statements:review', 'Review your statements'],
    ['statements:delete', 'Delete your statements']
  ]);
  await bob.getByRole('button', { name: 'Mark sensitive for statements:delete' }).click();
  await expect(bob.getByText('Sensitive · excluded from token exchange')).toBeVisible();
  await bob.getByRole('button', { name: 'Add a delegation', exact: true }).click();
  await bob.getByLabel('Source API identifier', { exact: true }).fill(reviews);
  await bob.getByLabel('Required source scope', { exact: true }).fill('reviews:submit');
  await bob.getByLabel('Scope to grant here', { exact: true }).fill('statements:review');
  await bob.getByRole('button', { name: 'Allow delegation', exact: true }).click();
  const waiting = bob.getByText(/^Waiting for @alice-\S+ to accept$/);
  await expect(waiting).toBeVisible();

  // An offer not yet accepted shows on no consent page.
  const request = authorization(appId, `${app}/callback`, 'openid reviews:submit');
  const consentPage = `${request.url}&resource=${encodeURIComponent(reviews)}`;
  await page.goto(consentPage);
  await expect(page.getByRole('heading', { name: 'Continue to Reviews?' })).toBeVisible();
  await expect(page.getByText('can also use other APIs as you')).toHaveCount(0);

  await page.goto(reviewsPage);
  const offers = page.locator('section', {
    has: page.getByRole('heading', { name: 'Other APIs it may call' })
  });
  await expect(offers.getByText(/^@bob-\S+$/)).toBeVisible();
  await expect(offers.getByText('Waiting for your answer')).toBeVisible();
  await shoot(page, 'apps/delegation-offer', offers);
  // `shoot` rewrote the forms' fields too, so they post what the page holds again.
  await page.goto(reviewsPage);
  await offers.getByRole('button', { name: /^Accept delegation from https:/ }).click();
  await expect(offers.getByText('Waiting for your answer')).toHaveCount(0);

  await bob.goto(bob.url());
  await expect(waiting).toHaveCount(0);
  await shoot(bob, 'apps/delegation', bob.locator('main'));

  await page.goto(consentPage);
  await expect(
    page.getByRole('heading', { name: 'Reviews API can also use other APIs as you' })
  ).toBeVisible();
  await shoot(page, 'apps/delegation-consent');
});
