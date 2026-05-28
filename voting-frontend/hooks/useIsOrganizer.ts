import { useEffect, useState } from 'react';
import { useGetAccountInfo } from '@multiversx/sdk-dapp/out/react/account/useGetAccountInfo';
import { useGetNetworkConfig } from '@multiversx/sdk-dapp/out/react/network/useGetNetworkConfig';
import { contractAddress } from '@/config';

export function useIsOrganizer() {
  const { address } = useGetAccountInfo();
  const { network } = useGetNetworkConfig();
  const [isOrganizer, setIsOrganizer] = useState<boolean>(false);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    if (!address) {
      setIsOrganizer(false);
      setLoading(false);
      return;
    }

    const checkOrganizer = async () => {
      try {
        setLoading(true);

        const response = await fetch(`${network.apiAddress}/vm-values/query`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            scAddress: contractAddress,
            funcName: 'isOrganizer',
            caller: address,
            args: [],
          }),
        });

        const data = await response.json();

        if (data.data?.data?.returnData && data.data.data.returnData.length > 0) {
          const resultBuffer = Buffer.from(data.data.data.returnData[0], 'base64');
          setIsOrganizer(resultBuffer.length > 0 && resultBuffer[0] === 1);
        } else {
          setIsOrganizer(false);
        }
      } catch {
        setIsOrganizer(false);
      } finally {
        setLoading(false);
      }
    };

    checkOrganizer();
  }, [address, network.apiAddress]);

  return { isOrganizer, loading };
}
