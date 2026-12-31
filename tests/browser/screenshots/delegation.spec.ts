import { expect, test } from '@playwright/test';
import {
  addPasskeys,
  authorization,
  giveAccess,
  registerApi,
  fillApp,
  signedUp,
  signUp
} from '../helpers';
import { handle, shoot } from './docs';

/** The app the screenshots register. Nothing serves it: they stop at its consent. */
const app = 'https://reviews.example';

/**
 * The guide to calling another API for a user: an API with its API client set,
 * another account's API offering it a delegation, which the first API's owner
 * accepts, then the consent page of an app using the first API, which says what
 * the delegation lets it do.
 */
test('calling another API for a user', async ({ page, context, browser }) => {
  await addPasskeys(context, page);
  await signUp(page, handle());

  await fillApp(page, 'public', 'Reviews', `${app}/callback`);
  await page.getByRole('button', { name: 'Register app', exact: true }).click();
  const appId = (await page.locator('#client-id').textContent()) ?? '';

  await fillApp(page, 'backend', 'Reviews API server', `${app}/api/callback`);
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
  await giveAccess(page, appId, 'reviews:submit');
  await page.getByRole('button', { name: 'Set the API client', exact: true }).click();
  await page.getByLabel('API client ID', { exact: true }).fill(serverId);
  await page.getByRole('button', { name: 'Save API client', exact: true }).click();
  await expect(page.getByText('Reviews API server (')).toBeVisible();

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
  const scope = 'openid reviews:submit';
  const consentPage = authorization(appId, `${app}/callback`, scope, reviews).url;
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
