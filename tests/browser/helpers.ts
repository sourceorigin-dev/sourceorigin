import { execFileSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import {
  expect,
  test,
  type Browser,
  type BrowserContext,
  type BrowserContextOptions,
  type CDPSession,
  type Page
} from '@playwright/test';

/** Auth's origin, which the suite's `baseURL` also names. */
export const authUrl = process.env.E2E_AUTH_URL ?? 'http://localhost:3000';

/**
 * The window sizes the pages must work at, the smallest phone to a wide desktop,
 * either side of the drawer's breakpoint. Few, and few pages each: auth's pages
 * share one request budget a minute, which the whole suite spends.
 */
export const viewports = [
  { name: 'small phone', width: 320, height: 568 },
  { name: 'tablet', width: 768, height: 1024 },
  { name: 'laptop', width: 1280, height: 800 },
  { name: 'desktop', width: 1920, height: 1080 }
];

/** Whether the page body scrolls sideways, which no page may. */
export async function scrollsSideways(page: Page): Promise<boolean> {
  return page.evaluate(
    () => document.documentElement.scrollWidth > document.documentElement.clientWidth
  );
}

/**
 * What every virtual authenticator of the tests is: one that keeps passkeys and
 * verifies its user without asking.
 */
const authenticator = {
  protocol: 'ctap2',
  hasResidentKey: true,
  hasUserVerification: true,
  isUserVerified: true,
  automaticPresenceSimulation: true
} as const;

/**
 * A virtual platform authenticator on `page`, which verifies its user without
 * asking. A `synced` one backs its credentials up, like a synced passkey.
 */
export async function addPasskeys(
  context: BrowserContext,
  page: Page,
  synced = false
): Promise<{ cdp: CDPSession; authenticatorId: string }> {
  const cdp = await context.newCDPSession(page);
  await cdp.send('WebAuthn.enable');
  const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: {
      ...authenticator,
      transport: 'internal',
      defaultBackupEligibility: synced,
      defaultBackupState: synced
    }
  });
  return { cdp, authenticatorId };
}

/** What a page told the password manager of an account's passkeys. */
type AcceptedCredentials = {
  rpId: string;
  /** The account's user handle, in unpadded base64url. */
  userId: string;
  /** The credential ID of every passkey that still signs in, in unpadded base64url. */
  allAcceptedCredentialIds: string[];
  /** Why Chromium refused the signal, if it did. */
  refused?: string;
};

/**
 * Records, on every page `context` loads from now on, what it tells the password
 * manager by `PublicKeyCredential.signalAllAcceptedCredentials`, once Chromium's
 * own has answered, so a call Chromium refuses says why.
 */
export async function recordAcceptedCredentials(context: BrowserContext): Promise<void> {
  await context.addInitScript(() => {
    type Signal = (options: AcceptedCredentials) => Promise<void>;
    const credentials = PublicKeyCredential as unknown as {
      signalAllAcceptedCredentials?: Signal;
    };
    const own = credentials.signalAllAcceptedCredentials?.bind(PublicKeyCredential);
    const told: AcceptedCredentials[] = [];
    (window as unknown as { told: AcceptedCredentials[] }).told = told;
    credentials.signalAllAcceptedCredentials = async (options) => {
      const call = { ...options, allAcceptedCredentialIds: [...options.allAcceptedCredentialIds] };
      try {
        await own?.(options);
      } catch (error) {
        call.refused = String(error);
        throw error;
      } finally {
        told.push(call);
      }
    };
  });
}

/**
 * Expects the page `page` shows to have told the password manager, once its
 * passkey script ran, that the passkeys the authenticators `authenticatorIds`
 * hold, and only those, still sign in, under their own RP ID and user handle.
 */
export async function expectAccepted(
  page: Page,
  cdp: CDPSession,
  ...authenticatorIds: string[]
): Promise<void> {
  const held = (
    await Promise.all(
      authenticatorIds.map((authenticatorId) =>
        cdp.send('WebAuthn.getCredentials', { authenticatorId })
      )
    )
  ).flatMap(({ credentials }) => credentials);
  const base64url = (value: string) => Buffer.from(value, 'base64').toString('base64url');
  // Waits for the call, which the page makes once its passkey script runs.
  const told = await (
    await page.waitForFunction(() =>
      (window as unknown as { told?: AcceptedCredentials[] }).told?.at(-1)
    )
  ).jsonValue();
  if (!told) throw new Error('The page told the password manager nothing.');
  expect(held.length).toBeGreaterThan(0);
  expect({ ...told, allAcceptedCredentialIds: told.allAcceptedCredentialIds.toSorted() }).toEqual({
    rpId: held[0].rpId,
    userId: base64url(held[0].userHandle ?? ''),
    allAcceptedCredentialIds: held
      .map((credential) => base64url(credential.credentialId))
      .toSorted()
  });
}

/** Why the tests make a change through a deployment's CLI, which every change needs. */
const reason = ['--reason', 'Browser tests'];

/**
 * Runs `command`, a deployment's CLI named by an environment variable such as
 * `E2E_GRANT_ADMIN`, with `args` appended, and returns what it printed.
 */
export function cli(command: string, ...args: string[]): string {
  const [program, ...given] = command.split(' ');
  return execFileSync(program, [...given, ...args], { encoding: 'utf8' });
}

// A command printing a new signup link, e.g. `just auth invite create`, for a
// deployment whose signup needs an invitation. The tests append its reason.
const invite = process.env.E2E_INVITE;

/**
 * Signs `handle` up with a passkey named `passkey`, and waits for the settings it
 * lands on. Signup takes the invitation of `link`, or of a link `E2E_INVITE`
 * prints, when set.
 */
export async function signUp(
  page: Page,
  handle: string,
  passkey = 'Passkey',
  link = invite ? cli(invite, ...reason).trim() : undefined
): Promise<void> {
  await page.goto(link ?? '/register');
  await page.getByLabel('Handle', { exact: true }).fill(handle);
  await page.getByLabel('Passkey name', { exact: true }).fill(passkey);
  await page.getByRole('button', { name: 'Create account with a passkey' }).click();
  await expect(page).toHaveURL('/settings');
}

/**
 * A second authenticator, which answers the next ceremonies: the first,
 * `authenticatorId`, holds the account's passkey already, so it stops answering.
 * Answers the second authenticator's ID.
 */
export async function secondAuthenticator(
  cdp: CDPSession,
  authenticatorId: string
): Promise<string> {
  await cdp.send('WebAuthn.setAutomaticPresenceSimulation', { authenticatorId, enabled: false });
  const second = await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: { ...authenticator, transport: 'usb' }
  });
  return second.authenticatorId;
}

/**
 * Signs in on another device, a browser of its own made with `options`, with a
 * copy of the passkey the authenticator `authenticatorId` holds, as a synced one
 * would be. Answers the device's page.
 */
export async function signInElsewhere(
  browser: Browser,
  cdp: CDPSession,
  authenticatorId: string,
  options: BrowserContextOptions = {}
): Promise<Page> {
  const { credentials } = await cdp.send('WebAuthn.getCredentials', { authenticatorId });
  const context = await browser.newContext(options);
  const page = await context.newPage();
  const synced = await addPasskeys(context, page);
  await synced.cdp.send('WebAuthn.addCredential', {
    authenticatorId: synced.authenticatorId,
    credential: credentials[0]
  });
  await page.goto('/login');
  await page.getByRole('button', { name: 'Sign in with a passkey', exact: true }).click();
  await expect(page).toHaveURL('/settings');
  return page;
}

/**
 * Adds a passkey named `name` from `page`'s sign-in methods, made by a
 * {@link secondAuthenticator}. Answers that authenticator's ID.
 */
export async function addSecondPasskey(
  page: Page,
  cdp: CDPSession,
  authenticatorId: string,
  name: string
): Promise<string> {
  const second = await secondAuthenticator(cdp, authenticatorId);
  await page.goto('/settings/sign-in');
  await page.getByRole('button', { name: 'Add a passkey', exact: true }).click();
  await page.getByLabel('New passkey name', { exact: true }).fill(name);
  await page.getByRole('button', { name: 'Create the passkey', exact: true }).click();
  await expect(page.getByText('The passkey was added.')).toBeVisible();
  return second;
}

/**
 * A page in a browser of its own, with a passkey authenticator, made with
 * `options`, such as JavaScript enabled where the project disables it.
 */
export async function withPasskeys(
  browser: Browser,
  options: BrowserContextOptions = {}
): Promise<Page> {
  const context = await browser.newContext(options);
  const page = await context.newPage();
  await addPasskeys(context, page);
  return page;
}

/** A browser of its own, with a passkey authenticator, signed up as `username`. */
export async function signedUp(browser: Browser, username: string): Promise<Page> {
  const page = await withPasskeys(browser);
  await signUp(page, username);
  return page;
}

/** The admin dashboard's origin, if the deployment serves one. */
export const adminUrl = process.env.E2E_ADMIN_URL ?? '';

/**
 * A command that makes the account named by its last argument an administrator,
 * for the reason before it, e.g. `just auth admin grant` or
 * `piquelctl app exec … -- auth-service --operator <you> admin grant`.
 */
const grantAdmin = process.env.E2E_GRANT_ADMIN ?? '';

/**
 * Skips the test it is called in, or every test of the file it is called at the
 * top of, unless the deployment serves the dashboard and `E2E_GRANT_ADMIN` makes
 * administrators.
 */
export function needsDashboard(): void {
  test.skip(
    !adminUrl || !grantAdmin,
    'Set E2E_ADMIN_URL and E2E_GRANT_ADMIN to run the dashboard tests.'
  );
}

/** A browser of its own, signed up as `handle`, an administrator. */
export async function administrator(browser: Browser, handle: string): Promise<Page> {
  const page = await signedUp(browser, handle);
  cli(grantAdmin, ...reason, handle);
  return page;
}

/**
 * Proves a passkey on auth's handoff page, where the dashboard sends a browser
 * signing in, or confirming a change: auth asks for one, for the dashboard
 * only, then the dashboard shows its page, confirmed.
 */
export async function confirmThroughAuth(admin: Page): Promise<void> {
  await expect(admin.getByRole('heading', { name: "Confirm it's you" })).toBeVisible();
  await admin.getByRole('button', { name: 'Confirm with a passkey', exact: true }).click();
  await admin.waitForURL((url) => url.origin === adminUrl);
}

/**
 * Opens the dashboard's `path`, signing in with a passkey on auth's handoff page
 * first if the browser has no dashboard session.
 */
export async function openDashboard(admin: Page, path: string): Promise<void> {
  await admin.goto(`${adminUrl}${path}`);
  if (new URL(admin.url()).origin !== adminUrl) await confirmThroughAuth(admin);
}

/**
 * Serves `origin`, a client application with no server, as a blank page through
 * DevTools, which also sees the redirects that reach it: Playwright's routes would
 * not, and would answer CORS preflights to auth themselves. Its fetches to auth are
 * then genuinely cross-origin. Chromium counts a page with no address as public, and
 * asks before it fetches auth on a local address, as in CI and on previews, so
 * `origin` is granted local network access. `modules` maps paths to JavaScript
 * files served from disk, such as the built SDK. The page declares an icon, so
 * Chromium never asks for `/favicon.ico`: nothing waits for that request, so its
 * answer could still be on its way when a test ends there, and fail.
 */
export async function serveClient(
  context: BrowserContext,
  cdp: CDPSession,
  origin: string,
  modules: Partial<Record<string, string>> = {}
): Promise<void> {
  await context.grantPermissions(['local-network-access'], { origin });
  await cdp.send('Fetch.enable', { patterns: [{ urlPattern: `${origin}/*` }] });
  cdp.on('Fetch.requestPaused', ({ requestId, request }) => {
    const module = modules[new URL(request.url).pathname];
    void cdp.send('Fetch.fulfillRequest', {
      requestId,
      responseCode: 200,
      responseHeaders: [
        { name: 'Content-Type', value: module === undefined ? 'text/html' : 'text/javascript' }
      ],
      body: (module === undefined
        ? Buffer.from('<!doctype html><title>Client</title><link rel="icon" href="data:,">')
        : readFileSync(module)
      ).toString('base64')
    });
  });
}

/** The origin of Mailpit's API, which receives the deployment's email. */
export const mailUrl = process.env.E2E_MAIL_URL ?? '';

/** Skips the test it is called in unless `E2E_MAIL_URL` names a Mailpit. */
export function needsMail(): void {
  test.skip(!mailUrl, 'Set E2E_MAIL_URL to the API of the Mailpit receiving the email.');
}

/**
 * The first match of `pattern` in the plain text of each email Mailpit received
 * for `address` that has one, newest first, once there are at least `count` of
 * them, waiting up to 15 seconds: auth sends email from a queue.
 */
export async function mailedAll(
  address: string,
  pattern: RegExp,
  count: number
): Promise<string[]> {
  type Search = { messages: { ID: string }[] };
  const query = new URLSearchParams({ query: `to:"${address}"` });
  for (const deadline = Date.now() + 15_000; Date.now() < deadline;) {
    const search = (await (await fetch(`${mailUrl}/api/v1/search?${query}`)).json()) as Search;
    const found: string[] = [];
    for (const { ID } of search.messages) {
      const { Text } = (await (await fetch(`${mailUrl}/api/v1/message/${ID}`)).json()) as {
        Text: string;
      };
      const match = pattern.exec(Text)?.[0];
      if (match) found.push(match);
    }
    if (found.length >= count) return found;
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  throw new Error(`Fewer than ${String(count)} emails to ${address} match ${pattern.source}.`);
}

/**
 * The first match of `pattern` in the plain text of the newest email Mailpit
 * received for `address` that has one, waiting up to 15 seconds for it.
 */
export async function mailed(address: string, pattern: RegExp): Promise<string> {
  const [newest] = await mailedAll(address, pattern, 1);
  return newest;
}

/**
 * Adds `address` to the account signed in on `page`, and answers the link its
 * confirmation email holds.
 */
export async function addAddress(page: Page, address: string): Promise<string> {
  await page.goto('/settings/emails');
  await page.getByRole('button', { name: 'Add an address', exact: true }).click();
  await page.getByLabel('Email address', { exact: true }).fill(address);
  await page.getByRole('button', { name: 'Send a confirmation link', exact: true }).click();
  await expect(
    page.getByText('We sent a confirmation link. Open it to confirm the address.')
  ).toBeVisible();
  return mailed(address, /https?:\/\/\S+\/settings\/emails\/verify#token=\S+/);
}

/** The developer console's choices for whether a new app has a backend, and so a secret. */
const backends = {
  backend: 'Yes, a web app with a backend',
  public: 'No, it runs in the browser or on a device'
};

/** Fills in the developer console's form for a new app, `name`, on `page`. */
export async function fillApp(
  page: Page,
  kind: keyof typeof backends,
  name: string,
  redirectUri: string
): Promise<void> {
  await page.goto('/developers/new');
  await page.getByLabel('App name', { exact: true }).fill(name);
  await page.getByLabel(backends[kind]).check();
  await page.getByRole('textbox', { name: 'Redirect URIs', exact: true }).fill(redirectUri);
}

/** Defines `scope`, described by `description`, on the API whose page `page` shows. */
export async function defineScope(page: Page, scope: string, description: string): Promise<void> {
  await page.getByRole('button', { name: 'Define a scope', exact: true }).click();
  await page.getByLabel('Scope', { exact: true }).fill(scope);
  await page.getByLabel('Description', { exact: true }).fill(description);
  await page.getByRole('button', { name: 'Define scope', exact: true }).click();
  await expect(page.getByText(description, { exact: true })).toBeVisible();
}

/**
 * Registers the API `name` at `identifier` in the developer console, with
 * `scopes` and their descriptions, and leaves `page` on the API's page.
 */
export async function registerApi(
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
  for (const [scope, description] of scopes) await defineScope(page, scope, description);
}

/** Lets the app `client` request `scopes`, separated by spaces, of the API whose page `page` shows. */
export async function giveAccess(page: Page, client: string, scopes: string): Promise<void> {
  await page.getByRole('button', { name: 'Give an app access', exact: true }).click();
  await page.getByLabel('Client ID', { exact: true }).fill(client);
  await page.getByLabel('Scopes', { exact: true }).fill(scopes);
  await page.getByRole('button', { name: 'Grant access', exact: true }).click();
  await expect(page.getByRole('button', { name: `Revoke the access of ${client}` })).toBeVisible();
}

/**
 * An authorization code request of `client` back to `redirectUri`, for `scope`,
 * and for the API `resource` if given, with a PKCE challenge whose `verifier`
 * redeems its code, and a `nonce`.
 */
export function authorization(
  client: string,
  redirectUri: string,
  scope = 'openid profile',
  resource?: string
) {
  const verifier = randomBytes(32).toString('base64url');
  const nonce = randomBytes(16).toString('base64url');
  const url = new URL('/oauth/authorize', authUrl);
  url.search = new URLSearchParams({
    client_id: client,
    redirect_uri: redirectUri,
    response_type: 'code',
    scope,
    code_challenge: createHash('sha256').update(verifier).digest('base64url'),
    code_challenge_method: 'S256',
    state: randomBytes(16).toString('base64url'),
    nonce,
    ...(resource === undefined ? {} : { resource })
  }).toString();
  return { url: url.href, verifier, nonce };
}

/** Whether a URL is the callback of the client whose origin is `client`. */
export function atCallback(client: string): (url: URL) => boolean {
  return (url) => url.origin === client && url.pathname === '/callback';
}

/**
 * Approves `app`'s consent page on `page`, and returns the code its callback, on
 * `origin`, receives.
 */
export async function consent(page: Page, app: string, origin: string): Promise<string> {
  await expect(page.getByRole('heading', { name: `Continue to ${app}?` })).toBeVisible();
  await page.getByRole('button', { name: 'Continue', exact: true }).click();
  await page.waitForURL((url) => url.origin === origin);
  return new URL(page.url()).searchParams.get('code') ?? '';
}
