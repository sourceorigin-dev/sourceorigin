import { test } from '@playwright/test';
import { administrator, needsDashboard, openDashboard } from '../helpers';
import { handle, shoot } from './docs';

needsDashboard();

/** The admin dashboard, as an administrator sees it. */
test('admin dashboard', async ({ browser }) => {
  const admin = await administrator(browser, handle('sam'));
  // Signing in to the dashboard asks for the passkey on auth's handoff page.
  await openDashboard(admin, '');
  await shoot(admin, 'admin/overview');
});
