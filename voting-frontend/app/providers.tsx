'use client';

import { ReactNode, useEffect, useState } from 'react';
import { initApp } from '@multiversx/sdk-dapp/out/methods/initApp/initApp';
import { EnvironmentsEnum } from '@multiversx/sdk-dapp/out/types/enums.types';
import { ThemesEnum } from '@multiversx/sdk-dapp/out/types/theme.types';
import { network, walletConnectV2ProjectId } from '@/config';
import { BatchTransactionsContextProvider } from '@/wrappers/BatchTransactionsContextProvider';

export function Providers({ children }: { children: ReactNode }) {
  const [initialized, setInitialized] = useState(false);

  useEffect(() => {
    initApp({
      storage: { getStorageCallback: () => sessionStorage },
      dAppConfig: {
        nativeAuth: true,
        environment: EnvironmentsEnum.devnet,
        network,
        theme: ThemesEnum.dark,
        providers: {
          walletConnect: { walletConnectV2ProjectId }
        }
      }
    })
      .then(() => setInitialized(true))
      .catch(() => setInitialized(true));
  }, []);

  if (!initialized) {
    return (
      <div style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        minHeight: '100vh',
        fontSize: '18px',
        color: '#666'
      }}>
        Initializing...
      </div>
    );
  }

  return (
    <BatchTransactionsContextProvider>
      {children}
    </BatchTransactionsContextProvider>
  );
}
