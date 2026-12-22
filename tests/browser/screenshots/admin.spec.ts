import { expect, test } from '@playwright/test';
import { administrator, needsDashboard, openDashboard } from '../helpers';
import { handle, shoot } from './docs';

needsDashboard();

/** The admin dashboard, as an administrator sees it. */
test('admin dashboard', async ({ browser }) => {
  const username = handle('sam');
  const admin = await administrator(browser, username);
  // Signing in to the dashboard asks for the passkey on auth's handoff page.
  await openDashboard(admin, '');
  await shoot(admin, 'admin/overview');
  await openDashboard(admin, '/registration-tokens/new');
  await expect(admin.getByRole('heading', { name: 'Create a registration token' })).toBeVisible();
  await shoot(admin, 'admin/registration-token');
  await admin.getByLabel('Label', { exact: true }).fill('Mail desktop');
  await admin.getByLabel('Reason').fill('Register a workstation');
  await admin.getByRole('button', { name: 'Create token' }).click();
  await admin.getByRole('link', { name: 'I saved it' }).click();
  await admin.getByRole('button', { name: /Revoke.*Mail desktop/ }).click();
  const dialog = admin.getByRole('dialog');
  await dialog.getByLabel('Reason').fill('Installation cancelled');
  await dialog.getByRole('button', { name: 'Revoke', exact: true }).click();
  await expect(admin.getByText('Revoked', { exact: true })).toBeVisible();

  await admin.goto('/developers/tokens');
  await admin.getByLabel('Label', { exact: true }).fill('Notes installer');
  await admin.getByRole('button', { name: 'Create token' }).click();
  await admin.getByRole('link', { name: 'I saved it' }).click();
  await openDashboard(admin, '/registration-tokens');
  const notes = admin.getByRole('row').filter({ hasText: 'Notes installer' });
  await expect(notes.getByRole('link', { name: `@${username}`, exact: true })).toBeVisible();
  await shoot(admin, 'admin/registration-tokens');
});
