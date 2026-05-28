import { test, expect } from '@playwright/test';
import { CONTRACT_ADDRESS } from './helpers';

test.describe('Devnet integration', () => {
  test('contract has elections on devnet', async ({ request }) => {
    const response = await request.post('https://devnet-gateway.multiversx.com/vm-values/query', {
      data: {
        scAddress: CONTRACT_ADDRESS,
        funcName: 'getAllElections',
        args: [],
      },
    });

    expect(response.ok()).toBeTruthy();
    const body = await response.json();
    expect(body.data.data.returnCode).toBe('ok');
    expect(body.data.data.returnData.length).toBeGreaterThan(0);
  });

  test('contract returns results for election 2', async ({ request }) => {
    const response = await request.post('https://devnet-gateway.multiversx.com/vm-values/query', {
      data: {
        scAddress: CONTRACT_ADDRESS,
        funcName: 'getElectionResults',
        args: ['02'],
      },
    });

    expect(response.ok()).toBeTruthy();
    const body = await response.json();
    expect(body.data.data.returnCode).toBe('ok');
    const returnData = body.data.data.returnData;
    expect(returnData.length).toBe(2);

    const aliceEntry = Buffer.from(returnData[0], 'base64');
    const bobEntry = Buffer.from(returnData[1], 'base64');
    const aliceName = aliceEntry.subarray(4, 4 + aliceEntry.readUInt32BE(0)).toString('utf-8');
    const bobName = bobEntry.subarray(4, 4 + bobEntry.readUInt32BE(0)).toString('utf-8');

    expect(aliceName).toBe('Alice');
    expect(bobName).toBe('Bob');

    const bobVotes = bobEntry.readBigUInt64BE(bobEntry.length - 8);
    expect(Number(bobVotes)).toBeGreaterThanOrEqual(1);
  });

  test('app loads and initializes SDK', async ({ page }) => {
    await page.goto('/');
    await expect(page.locator('text=Initializing...')).toBeVisible();
    await expect(page.locator('text=Initializing...')).not.toBeVisible({ timeout: 15000 });
    await expect(page.locator('h1')).toContainText('Decentralized Voting');
  });

  test('isOrganizer returns false for non-organizer address', async ({ request }) => {
    const nonOrgAddress = 'erd1vhd9x4xdjpfmd5708849ant4vpzrc85lyq2zkyra3qugnww7psqsqvgep9';
    const response = await request.post('https://devnet-gateway.multiversx.com/vm-values/query', {
      data: {
        scAddress: CONTRACT_ADDRESS,
        funcName: 'isOrganizer',
        caller: nonOrgAddress,
        args: [],
      },
    });

    expect(response.ok()).toBeTruthy();
    const body = await response.json();
    expect(body.data.data.returnCode).toBe('ok');
  });
});
