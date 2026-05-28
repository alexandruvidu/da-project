import { Page } from '@playwright/test';

export const TEST_ADDRESS = 'erd1vhd9x4xdjpfmd5708849ant4vpzrc85lyq2zkyra3qugnww7psqsqvgep9';
export const ORGANIZER_ADDRESS = 'erd1nuapf0ut6cmul9l250fe2qmnd0j0y7ql2lmdglfzh2ygzukx2uvqh6vkuc';
export const CONTRACT_ADDRESS = 'erd1qqqqqqqqqqqqqpgqrqguh0tqmt59gzhf0pje5vq0knmy9zfc2uvqwputay';

export async function injectWalletState(page: Page, address: string) {
  await page.addInitScript((addr) => {
    const loginInfo = {
      loginMethod: 'extension',
      isLoggedIn: true,
    };
    const accountInfo = {
      address: addr,
      balance: '1000000000000000000',
      nonce: 0,
    };
    window.__TEST_LOGIN_INFO__ = loginInfo;
    window.__TEST_ACCOUNT_INFO__ = accountInfo;
  }, address);
}

declare global {
  interface Window {
    __TEST_LOGIN_INFO__?: {
      loginMethod: string;
      isLoggedIn: boolean;
    };
    __TEST_ACCOUNT_INFO__?: {
      address: string;
      balance: string;
      nonce: number;
    };
  }
}

export function mockElections(now: number) {
  return [
    {
      id: 1,
      name: 'Test Commit Election',
      start_time: now - 3600,
      commit_end_time: now + 3600,
      end_time: now + 7200,
      candidates: ['Alice', 'Bob', 'Charlie'],
      merkle_root: '843c60aaf604c81b9ca28a3211ca51e740c225bfc9515d5631fed93db1c89f52',
    },
    {
      id: 2,
      name: 'Test Reveal Election',
      start_time: now - 7200,
      commit_end_time: now - 3600,
      end_time: now + 3600,
      candidates: ['Option A', 'Option B'],
      merkle_root: '4089235f9a4357602cbf6143440f675a4127c2c96c8bb59553d09057ee5fb6ea',
    },
    {
      id: 3,
      name: 'Finalized Election',
      start_time: now - 86400,
      commit_end_time: now - 72000,
      end_time: now - 43200,
      candidates: ['Yes', 'No'],
      merkle_root: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
    },
    {
      id: 4,
      name: 'Upcoming Election',
      start_time: now + 86400,
      commit_end_time: now + 172800,
      end_time: now + 259200,
      candidates: ['Candidate 1', 'Candidate 2'],
      merkle_root: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
    },
  ];
}
