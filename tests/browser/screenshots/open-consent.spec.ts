import { expect, test } from '@playwright/test';
import { addPasskeys, authorization, cli, signUp } from '../helpers';
import { handle, shoot } from './docs';

test('consent for a client under open registration limits', async ({ context, page }) => {
  const command = process.env.E2E_AUTH_CLI;
  if (!command) throw new Error('Set E2E_AUTH_CLI as just docs screenshots does.');
  const id = handle('notes');
  const callback = 'https://notes.example/callback';
  const reason = ['--reason', 'Show an open registration in the guide'];
  cli(command, 'client', 'create', id, '--name', 'Notes', '--redirect-uri', callback, ...reason);
  cli(command, 'client', 'update', id, '--registration-policy', 'open', ...reason);
  await addPasskeys(context, page);
  await signUp(page, handle());
  await page.goto(authorization(id, callback, 'openid profile email').url);
  await expect(page.getByText(/^Unverified app/)).toBeVisible();
  await shoot(page, 'apps/open-consent');
});
