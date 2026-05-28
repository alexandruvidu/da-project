'use client';

import { useState, useEffect, useCallback } from 'react';
import {
  AbiRegistry,
  Address,
  SmartContractTransactionsFactory,
  TransactionsFactoryConfig,
} from '@multiversx/sdk-core';
import { useGetAccountInfo } from '@multiversx/sdk-dapp/out/react/account/useGetAccountInfo';
import { useGetNetworkConfig } from '@multiversx/sdk-dapp/out/react/network/useGetNetworkConfig';
import { contractAddress } from '@/config';
import votingAppAbi from '@/contracts/voting-app.abi.json';
import { signAndSendTransactions } from '@/helpers/signAndSendTransactions';
import { Modal } from './Modal';

interface CreateElectionFormProps {
  onClose: () => void;
  onSuccess: () => void;
  nextElectionId: number;
}

export function CreateElectionForm({ onClose, onSuccess, nextElectionId }: CreateElectionFormProps) {
  const { address } = useGetAccountInfo();
  const { network } = useGetNetworkConfig();

  const [formData, setFormData] = useState({
    name: '',
    startDate: '',
    startTime: '',
    commitEndDate: '',
    commitEndTime: '',
    endDate: '',
    endTime: '',
    candidates: '',
    merkleRoot: ''
  });
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [rootStatus, setRootStatus] = useState<'idle' | 'loading' | 'success' | 'error'>('idle');
  const [rootError, setRootError] = useState('');
  const [formError, setFormError] = useState<string | null>(null);

  const fetchMerkleRoot = useCallback(async () => {
    if (nextElectionId <= 0) return;
    setRootStatus('loading');
    setRootError('');
    try {
      const res = await fetch(`/api/merkle-root?electionId=${nextElectionId}`);
      if (!res.ok) {
        const body = await res.json().catch(() => ({ error: 'Unknown error' }));
        throw new Error(body.error ?? `HTTP ${res.status}`);
      }
      const data = await res.json() as { root: string; addressCount: number };
      setFormData(prev => ({ ...prev, merkleRoot: data.root }));
      setRootStatus('success');
    } catch (err) {
      setRootStatus('error');
      setRootError(err instanceof Error ? err.message : 'Failed to fetch root');
    }
  }, [nextElectionId]);

  useEffect(() => {
    fetchMerkleRoot();
  }, [fetchMerkleRoot]);

  const nowUTC = new Date();
  const minDate = nowUTC.toISOString().split('T')[0];
  const minTime = nowUTC.toISOString().split('T')[1].slice(0, 5);

  const toTs = (date: string, time: string) =>
    Math.floor(new Date(`${date}T${time}:00Z`).getTime() / 1000);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError(null);
    setIsSubmitting(true);

    try {
      const startTs = toTs(formData.startDate, formData.startTime);
      const commitEndTs = toTs(formData.commitEndDate, formData.commitEndTime);
      const endTs = toTs(formData.endDate, formData.endTime);

      const candidatesList = formData.candidates
        .split(',')
        .map(c => c.trim())
        .filter(c => c.length > 0);

      if (candidatesList.length === 0) {
        setFormError('Please add at least one candidate.');
        return;
      }

      if (commitEndTs <= startTs) {
        setFormError('Commit deadline must be after start time.');
        return;
      }
      if (endTs <= commitEndTs) {
        setFormError('Reveal deadline must be after commit deadline.');
        return;
      }

      const normalizedRoot = formData.merkleRoot.trim().replace(/^0x/i, '').toLowerCase();
      if (!/^[0-9a-f]{64}$/.test(normalizedRoot)) {
        setFormError('Please provide a valid 32-byte Merkle root (64 hex chars).');
        return;
      }

      const abi = AbiRegistry.create(votingAppAbi);
      const scFactory = new SmartContractTransactionsFactory({
        config: new TransactionsFactoryConfig({ chainID: network.chainId }),
        abi
      });

      const transaction = await scFactory.createTransactionForExecute(
        new Address(address),
        {
          contract: new Address(contractAddress),
          function: 'createElection',
          gasLimit: BigInt(10_000_000),
          arguments: [
            formData.name,
            BigInt(startTs),
            BigInt(commitEndTs),
            BigInt(endTs),
            Buffer.from(normalizedRoot, 'hex'),
            ...candidatesList,
          ]
        }
      );

      await signAndSendTransactions({
        transactions: [transaction],
        transactionsDisplayInfo: {
          processingMessage: 'Creating election...',
          errorMessage: 'Error creating election',
          successMessage: 'Election created!'
        }
      });

      onSuccess();
      onClose();
    } catch (error) {
      console.error('Error creating election:', error);
      setFormError(error instanceof Error ? error.message : 'Failed to create election.');
    } finally {
      setIsSubmitting(false);
    }
  };

  const set = (key: keyof typeof formData, value: string) =>
    setFormData(prev => ({ ...prev, [key]: value }));

  const inputCls = "w-full px-3 py-2 border rounded border-gray-200 dark:border-zinc-600 bg-white dark:bg-zinc-700 text-gray-800 dark:text-zinc-200";

  return (
    <Modal title="Create Election" onClose={onClose} maxWidth="max-w-2xl">
      {formError && (
        <div className="mb-4 p-3 rounded bg-red-50 dark:bg-red-900/20 border border-red-200 dark:border-red-800">
          <p className="text-sm text-red-700 dark:text-red-300">{formError}</p>
        </div>
      )}

      <form onSubmit={handleSubmit} className="space-y-4">
        <div>
          <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Election Name</label>
          <input type="text" required value={formData.name}
            onChange={e => set('name', e.target.value)}
            className={inputCls}
            placeholder="e.g., Board of Directors 2025" />
        </div>

        <p className="text-xs text-gray-400 dark:text-zinc-500">All times are UTC.</p>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Start Date</label>
            <input type="date" required min={minDate} value={formData.startDate}
              onChange={e => set('startDate', e.target.value)}
              className={inputCls} />
          </div>
          <div>
            <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Start Time</label>
            <input type="time" required value={formData.startTime}
              min={formData.startDate === minDate ? minTime : undefined}
              onChange={e => set('startTime', e.target.value)}
              className={inputCls} />
          </div>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Commit Deadline Date</label>
            <input type="date" required min={formData.startDate || minDate} value={formData.commitEndDate}
              onChange={e => set('commitEndDate', e.target.value)}
              className={inputCls} />
          </div>
          <div>
            <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Commit Deadline Time</label>
            <input type="time" required value={formData.commitEndTime}
              onChange={e => set('commitEndTime', e.target.value)}
              className={inputCls} />
          </div>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Reveal Deadline Date</label>
            <input type="date" required min={formData.commitEndDate || formData.startDate || minDate}
              value={formData.endDate}
              onChange={e => set('endDate', e.target.value)}
              className={inputCls} />
          </div>
          <div>
            <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Reveal Deadline Time</label>
            <input type="time" required value={formData.endTime}
              onChange={e => set('endTime', e.target.value)}
              className={inputCls} />
          </div>
        </div>

        <div>
          <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Candidates (comma-separated)</label>
          <textarea required value={formData.candidates}
            onChange={e => set('candidates', e.target.value)}
            className={inputCls}
            rows={2} placeholder="Alice, Bob, Charlie" />
        </div>

        <div>
          <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">
            Merkle Root (hex)
            <span className="ml-2 text-xs font-normal text-gray-400 dark:text-zinc-500">
              Election #{nextElectionId}
            </span>
          </label>
          <div className="flex gap-2">
            <input type="text" required value={formData.merkleRoot}
              onChange={e => set('merkleRoot', e.target.value)}
              className={`${inputCls} font-mono text-sm flex-1`}
              placeholder="64 hex chars, optionally 0x-prefixed" />
            <button type="button" onClick={fetchMerkleRoot}
              disabled={rootStatus === 'loading'}
              className="px-3 py-2 text-xs border rounded border-gray-200 dark:border-zinc-600 hover:bg-gray-50 dark:hover:bg-zinc-700 text-gray-700 dark:text-zinc-300 disabled:opacity-50 whitespace-nowrap"
              title="Fetch from merkle-service">
              {rootStatus === 'loading' ? '...' : '↻ Fetch'}
            </button>
          </div>
          {rootStatus === 'success' && (
            <p className="text-xs text-green-600 dark:text-green-400 mt-1">
              Root loaded automatically from merkle-service.
            </p>
          )}
          {rootStatus === 'error' && (
            <p className="text-xs text-amber-600 dark:text-amber-400 mt-1">
              {rootError} — paste manually or click Fetch to retry.
            </p>
          )}
          {rootStatus === 'idle' && (
            <p className="text-xs text-gray-400 dark:text-zinc-500 mt-1">
              Auto-generated from <code>merkle-service</code>, or paste manually.
            </p>
          )}
        </div>

        <div className="flex gap-3 pt-2">
          <button type="button" onClick={onClose}
            className="flex-1 px-4 py-2 border border-gray-200 dark:border-zinc-600 rounded hover:bg-gray-50 dark:hover:bg-zinc-700 text-sm text-gray-700 dark:text-zinc-300">Cancel</button>
          <button type="submit" disabled={isSubmitting}
            className="flex-1 px-4 py-2 bg-blue-600 text-white rounded hover:bg-blue-700 disabled:bg-gray-300 dark:disabled:bg-zinc-600 disabled:cursor-not-allowed text-sm">
            {isSubmitting ? 'Creating...' : 'Create Election'}
          </button>
        </div>
      </form>
    </Modal>
  );
}
