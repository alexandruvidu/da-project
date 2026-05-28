import { test, expect } from '@playwright/test';

test.describe('Unauthenticated user', () => {
  test('shows the app title and connect wallet prompt', async ({ page }) => {
    await page.goto('/');
    await expect(page.locator('h1')).toContainText('Decentralized Voting');
    await expect(page.getByRole('button', { name: /connect wallet/i })).toBeVisible();
  });

  test('shows the connect wallet card with description', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByText(/connect your multiversx wallet/i)).toBeVisible();
    await expect(page.getByText(/secure blockchain elections/i)).toBeVisible();
  });

  test('shows the footer', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByText(/built on multiversx/i)).toBeVisible();
    await expect(page.getByText(/secure.*transparent.*decentralized/i)).toBeVisible();
  });

  test('does not show election list when not logged in', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByText('All Elections')).not.toBeVisible();
  });

  test('does not show logout button when not logged in', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByRole('button', { name: /logout/i })).not.toBeVisible();
  });
});
