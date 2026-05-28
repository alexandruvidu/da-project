'use client';

import { useState, useEffect, useCallback } from 'react';
import { ProxyNetworkProvider, Address, AbiRegistry, SmartContractController } from '@multiversx/sdk-core';
import { useGetNetworkConfig } from '@multiversx/sdk-dapp/out/react/network/useGetNetworkConfig';
import { contractAddress } from '@/config';
import votingAppAbi from '@/contracts/voting-app.abi.json';
import { Election, ElectionResult } from '@/types/election';

function createController(apiAddress: string, chainId: string) {
  const provider = new ProxyNetworkProvider(apiAddress);
  const abiRegistry = AbiRegistry.create(votingAppAbi);
  return new SmartContractController({
    chainID: chainId,
    networkProvider: provider,
    abi: abiRegistry,
  });
}

function toBigIntNumber(value: unknown): number {
  if (typeof value === 'number') return value;
  if (typeof value === 'bigint') return Number(value);
  return Number(String(value ?? 0));
}

function extractMerkleRoot(value: unknown): string {
  if (value === undefined || value === null) return '';
  const hex = String(
    typeof value === 'object' && value !== null && 'valueOf' in value
      ? (value as { valueOf: () => unknown }).valueOf()
      : value
  ).trim().replace(/^0x/i, '').toLowerCase();
  return /^[0-9a-f]{64}$/.test(hex) ? hex : '';
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type AbiDecoded = Record<string, any>;

export function useGetAllElections() {
  const { network } = useGetNetworkConfig();
  const [elections, setElections] = useState<Election[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const fetchElections = useCallback(async () => {
    try {
      setLoading(true);
      setError(null);

      const controller = createController(network.apiAddress, network.chainId);

      const query = controller.createQuery({
        contract: new Address(contractAddress),
        function: 'getAllElections',
        arguments: []
      });

      const response = await controller.runQuery(query);
      const parsed = controller.parseQueryResponse(response);
      const list = (parsed[0] || []) as AbiDecoded[];

      const mapped: Election[] = list.map((e) => ({
        id: toBigIntNumber(e.id),
        name: String(e.name),
        start_time: toBigIntNumber(e.start_time),
        commit_end_time: toBigIntNumber(e.commit_end_time),
        end_time: toBigIntNumber(e.end_time),
        candidates: e.candidates
          ? (e.candidates as Array<{ toString: () => string }>).map(c => c.toString())
          : [],
        merkle_root: extractMerkleRoot(e.merkle_root),
      }));

      mapped.sort((a, b) => b.id - a.id);
      setElections(mapped);
    } catch (err) {
      console.error('Error fetching elections:', err);
      setError('Failed to fetch elections');
    } finally {
      setLoading(false);
    }
  }, [network.apiAddress, network.chainId]);

  useEffect(() => {
    if (network.apiAddress) fetchElections();
  }, [fetchElections, network.apiAddress]);

  return { elections, loading, error, refetch: fetchElections };
}

export function useGetElectionResults(electionId: number | null) {
  const { network } = useGetNetworkConfig();
  const [results, setResults] = useState<ElectionResult[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const fetchResults = useCallback(async () => {
    if (electionId === null) return;
    try {
      setLoading(true);
      setError(null);

      const controller = createController(network.apiAddress, network.chainId);

      const query = controller.createQuery({
        contract: new Address(contractAddress),
        function: 'getElectionResults',
        arguments: [electionId]
      });

      const response = await controller.runQuery(query);
      const parsed = controller.parseQueryResponse(response);
      const list = (parsed[0] || []) as AbiDecoded[];

      const mapped: ElectionResult[] = list
        .map((tuple) => {
          const candidate = String(tuple.field0 ?? tuple[0] ?? '').trim();
          const votes = toBigIntNumber(tuple.field1 ?? tuple[1]);
          if (!candidate || candidate.length > 100) return null;
          if (candidate.split('').some(ch => ch.charCodeAt(0) < 32)) return null;
          return { candidate, votes };
        })
        .filter((r): r is ElectionResult => r !== null);

      setResults(mapped);
    } catch (err) {
      console.error('Error fetching results:', err);
      setError('Failed to fetch results');
    } finally {
      setLoading(false);
    }
  }, [electionId, network.apiAddress, network.chainId]);

  useEffect(() => {
    if (network.apiAddress) fetchResults();
  }, [fetchResults, network.apiAddress]);

  return { results, loading, error, refetch: fetchResults };
}
