import { expect, type APIRequestContext, type Locator, type Page } from '@playwright/test';
import { adminUrl, authUrl } from '../helpers';

/**
 * Helpers for the documentation's screenshots, which `just docs screenshots` takes
 * into `docs/images/`. Each run signs up new accounts on a real deployment, so
 * `shoot` first rewrites what changes from run to run into what the guides show:
 * the handle, hosts, IDs and dates.
 */

/**
 * A new handle, which every screenshot shows as `name`: `just docs screenshots`
 * runs on a fresh database, but a spec may run twice against one deployment.
 */
export function handle(name = 'alice'): string {
  return `${name}-docs${Date.now().toString(36)}`;
}

/** Register Notes desktop, leave its installer token with one use left and return the client ID. */
export async function registerDesktop(page: Page): Promise<string> {
  await page.goto('/developers/tokens');
  await page.getByLabel('Label', { exact: true }).fill('Notes installer');
  await page.getByLabel('Maximum registrations').fill('2');
  await page.getByRole('button', { name: 'Create token' }).click();
  const token = await page.locator('#registration-token').innerText();
  const response = await page.request.post(`${authUrl}/oauth/register`, {
    headers: { authorization: `Bearer ${token}` },
    data: {
      client_name: 'Notes desktop',
      redirect_uris: ['https://notes.example/callback'],
      token_endpoint_auth_method: 'none'
    }
  });
  expect(response.status()).toBe(201);
  const { client_id: id } = (await response.json()) as { client_id: string };
  await page.getByRole('link', { name: 'I saved it' }).click();
  await expect(page.getByRole('link', { name: 'Notes desktop', exact: true })).toHaveAttribute(
    'href',
    `/developers/clients/${id}`
  );
  return id;
}

/** The deployment's ClickHouse, which `just docs screenshots` names, and its owner's password. */
const analytics = {
  url: process.env.E2E_ANALYTICS_URL ?? '',
  password: process.env.E2E_ANALYTICS_PASSWORD ?? ''
};

/**
 * Runs `sql` on the deployment's analytics database as its owner, with each of
 * `params` bound to its `{name:String}`: the rows a guide's page charts, which a
 * new deployment hasn't counted yet. Fails unless `just docs screenshots` named
 * the database.
 */
export async function analyticsQuery(
  request: APIRequestContext,
  sql: string,
  params: Record<string, string> = {}
): Promise<void> {
  if (!analytics.url || !analytics.password) {
    throw new Error(
      'Set E2E_ANALYTICS_URL and E2E_ANALYTICS_PASSWORD, as `just docs screenshots` does.'
    );
  }
  const url = new URL('/', analytics.url);
  url.searchParams.set('database', 'sourceorigin');
  for (const [name, value] of Object.entries(params)) url.searchParams.set(`param_${name}`, value);
  const response = await request.post(url.href, {
    data: sql,
    headers: { authorization: `Basic ${btoa(`sourceorigin:${analytics.password}`)}` }
  });
  expect(response.ok(), await response.text()).toBe(true);
}

/** The hosts the guides name, for the deployment's own. */
const shownHosts: [string, string][] = [
  [new URL(authUrl).host, 'auth.sourceorigin.dev'],
  ...(adminUrl ? [[new URL(adminUrl).host, 'admin.sourceorigin.dev'] as [string, string]] : [])
];

/**
 * Saves `page` as `docs/images/<name>.png`: the element `area`, or the window,
 * 1280 by 800 pixels, in the dark theme the `docs` project asks for. It first replaces, in the page's text, every handle from
 * `handle` with its name, the deployment's hosts with production's, IDs and device
 * codes with fixed ones, and every date with the same one, so the image changes only when the page
 * does. Run with `--update-snapshots=changed`, an image is rewritten only then.
 */
export async function shoot(page: Page, name: string, area?: Locator): Promise<void> {
  await page.setViewportSize({ width: 1280, height: 800 });
  // No focus ring on whatever the spec typed into last.
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await page.evaluate(
    ({ shownHosts }) => {
      let ids = 0;
      const seen = new Map<string, string>();
      // The same ID gets the same stand-in everywhere on the page.
      const id = (value: string) => {
        if (!seen.has(value)) {
          ids += 1;
          seen.set(value, `0195f3a2-7c4d-7e6a-9b1f-${String(ids).padStart(12, '0')}`);
        }
        return seen.get(value) ?? value;
      };
      // A chart's days, such as `Nov 3`: the newest becomes the guides' date,
      // and each other keeps its distance from it.
      const months = 'Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec'.split(' ');
      const chartDay = /\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) (\d{1,2})\b/g;
      const dayMs = 86_400_000;
      const time = (month: string, date: string) => {
        const year = new Date().getUTCFullYear();
        const at = Date.UTC(year, months.indexOf(month), Number(date));
        return at > Date.now() + dayMs
          ? Date.UTC(year - 1, months.indexOf(month), Number(date))
          : at;
      };
      // Each text on its own: the page's whole text runs a chart's labels together.
      const texts: Text[] = [];
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        texts.push(node as Text);
      }
      const newest = Math.max(
        ...texts.flatMap((text) =>
          [...text.textContent.matchAll(chartDay)].map(([, month, date]) => time(month, date))
        )
      );
      const shownDay = (_: string, month: string, date: string) => {
        const shown = new Date(Date.UTC(2026, 4, 12) - (newest - time(month, date)));
        return `${months[shown.getUTCMonth()]} ${String(shown.getUTCDate())}`;
      };
      const replacements: [RegExp, string | ((match: string, ...groups: string[]) => string)][] = [
        // Hosts first: a preview's host may contain what looks like a handle.
        ...shownHosts.map(
          ([from, to]) => [new RegExp(from.replaceAll('.', '\\.'), 'g'), to] as [RegExp, string]
        ),
        [/\b([a-z]+)-docs[a-z0-9]+\b/g, '$1'],
        [/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, id],
        // Client IDs, which auth generates for the apps accounts register.
        [/\bc_[a-z2-7]{20}\b/g, 'c_nq4dx3vlr2kmt7wzbyp5'],
        // The code a device shows its user.
        [/\b[BCDFGHJKLMNPQRSTVWXZ]{4}-[BCDFGHJKLMNPQRSTVWXZ]{4}\b/g, 'BDFG-HJKL'],
        [
          /\b(Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday) \d{1,2} [A-Z][a-z]+ \d{4}\b/g,
          'Tuesday 12 May 2026'
        ],
        [/\b\d{1,2} [A-Z][a-z]{2} \d{4} \d{2}:\d{2}\b/g, '12 May 2026 09:41'],
        [/\b\d{1,2} [A-Z][a-z]{2} \d{4}\b/g, '12 May 2026'],
        [chartDay, shownDay],
        // A time alone, under a heading naming its day, as the history shows it,
        // but not an hour a page names, such as Insights' `by 02:00 UTC`.
        [/(?<!by )\b\d{2}:\d{2} UTC\b/g, '09:41 UTC'],
        [/\bActive \d+ \w+ ago\b/g, 'Active 2 minutes ago'],
        // Trace IDs, and the host of the container a command ran in.
        [/\b[0-9a-f]{32}\b/g, '4bf92f3577b34da6a3ce929d0e0e4736'],
        [/@[0-9a-f]{12}\b/g, '@auth'],
        [/\b(\d{1,3}\.){3}\d{1,3}\b/g, '203.0.113.7'],
        [/\b[0-9a-f]{1,4}(:[0-9a-f]{0,4}){2,7}\b/g, '2001:db8::7']
      ];
      // Every replacement, in order.
      const rewrite = (text: string) =>
        replacements.reduce(
          (done, [pattern, replacement]) =>
            done.replace(pattern, replacement as (match: string, ...groups: string[]) => string),
          text
        );
      for (const text of texts) {
        text.textContent = rewrite(text.textContent);
      }
      for (const input of document.querySelectorAll('input')) {
        input.value = rewrite(input.value);
      }
    },
    { shownHosts }
  );
  const path = `${name}.png`.split('/');
  const options = { animations: 'disabled' } as const;
  await (area
    ? expect(area).toHaveScreenshot(path, options)
    : expect(page).toHaveScreenshot(path, options));
}
