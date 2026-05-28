'use client';

import { useState } from 'react';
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
import {
  loadCommit,
  clearCommit,
  computeCommitment,
  fromHex,
  toHex,
} from '@/helpers/crypto';
import { Election } from '@/types/election';
import { Modal } from './Modal';

interface RevealVoteModalProps {
  election: Election;
  onClose: () => void;
  onSuccess: () => void;
}

export function RevealVoteModal({ election, onClose, onSuccess }: RevealVoteModalProps) {
  const { address } = useGetAccountInfo();
  const { network } = useGetNetworkConfig();

  const saved = loadCommit(election.id, address);

  const [candidate, setCandidate] = useState(saved?.candidate ?? '');
  const [saltHex, setSaltHex] = useState(saved?.saltHex ?? '');
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [successMsg, setSuccessMsg] = useState<string | null>(null);

  const handleReveal = async () => {
    setFormError(null);
    setSuccessMsg(null);

    if (!candidate.trim()) {
      setFormError('Please select the candidate you committed to.');
      return;
    }
    if (!/^[0-9a-f]{64}$/.test(saltHex.trim())) {
      setFormError('Salt must be 64 hex characters (32 bytes).');
      return;
    }

    setIsSubmitting(true);
    try {
      const saltBytes = fromHex(saltHex.trim());

      const recomputed = computeCommitment(candidate.trim(), saltBytes);
      const localCommit = saved
        ? computeCommitment(saved.candidate, fromHex(saved.saltHex))
        : null;

      if (localCommit && toHex(recomputed) !== toHex(localCommit)) {
        if (!confirm('The candidate/salt does not match your saved commitment. Proceed anyway?')) {
          return;
        }
      }

      const abi = AbiRegistry.create(votingAppAbi);
      const scFactory = new SmartContractTransactionsFactory({
        config: new TransactionsFactoryConfig({ chainID: network.chainId }),
        abi,
      });

      const transaction = await scFactory.createTransactionForExecute(
        new Address(address),
        {
          contract: new Address(contractAddress),
          function: 'revealVote',
          gasLimit: 50_000_000n,
          arguments: [
            BigInt(election.id),
            candidate.trim(),
            Buffer.from(saltHex.trim(), 'hex'),
          ],
        }
      );

      await signAndSendTransactions({
        transactions: [transaction],
        transactionsDisplayInfo: {
          processingMessage: 'Revealing vote...',
          errorMessage: 'Error revealing vote',
          successMessage: 'Vote revealed and counted!',
        },
      });

      clearCommit(election.id, address);
      setSuccessMsg('Vote revealed and counted.');
      onSuccess();
      setTimeout(onClose, 2000);
    } catch (error) {
      console.error('Reveal error:', error);
      setFormError(`Failed to reveal: ${error instanceof Error ? error.message : 'Unknown error'}`);
    } finally {
      setIsSubmitting(false);
    }
  };

  const revealDeadline = election.end_time
    ? new Date(election.end_time * 1000).toLocaleString()
    : '';

  return (
    <Modal title={`Reveal Vote — ${election.name}`} onClose={onClose}>
      {revealDeadline && (
        <p className="text-sm text-gray-500 dark:text-zinc-400 mb-4">
          Reveal deadline: {revealDeadline}
        </p>
      )}

      {formError && (
        <div className="mb-4 p-3 rounded bg-red-50 dark:bg-red-900/20 border border-red-200 dark:border-red-800">
          <p className="text-sm text-red-700 dark:text-red-300">{formError}</p>
        </div>
      )}

      {successMsg && (
        <div className="mb-4 p-3 rounded bg-green-50 dark:bg-green-900/20 border border-green-200 dark:border-green-800">
          <p className="text-sm text-green-700 dark:text-green-300">{successMsg}</p>
        </div>
      )}

      {!saved && (
        <div className="bg-yellow-50 dark:bg-yellow-900/20 border border-yellow-200 dark:border-yellow-800 rounded p-3 mb-4">
          <p className="text-sm text-yellow-700 dark:text-yellow-300">
            No saved commit found locally. Enter your candidate and salt manually.
          </p>
        </div>
      )}

      <div className="mb-4">
        <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Candidate</label>
        {election.candidates.length > 0 ? (
          <div className="space-y-2">
            {election.candidates.map(c => (
              <label
                key={c}
                className={`block p-3 border rounded cursor-pointer transition-colors ${
                  candidate === c
                    ? 'border-orange-400 bg-orange-50 dark:bg-orange-900/30'
                    : 'border-gray-200 dark:border-zinc-600 hover:border-gray-300 dark:hover:border-zinc-500'
                }`}
              >
                <input
                  type="radio"
                  name="revealCandidate"
                  value={c}
                  checked={candidate === c}
                  onChange={e => setCandidate(e.target.value)}
                  className="mr-3"
                />
                <span className="text-gray-800 dark:text-zinc-200">{c}</span>
                {saved?.candidate === c && (
                  <span className="ml-2 text-xs text-teal-600 dark:text-teal-400">(your committed choice)</span>
                )}
              </label>
            ))}
          </div>
        ) : (
          <input
            type="text"
            value={candidate}
            onChange={e => setCandidate(e.target.value)}
            className="w-full px-3 py-2 border rounded border-gray-200 dark:border-zinc-600 bg-white dark:bg-zinc-700 text-gray-800 dark:text-zinc-200"
            placeholder="Exact candidate name you committed to"
          />
        )}
      </div>

      <div className="mb-5">
        <label className="block text-sm font-medium mb-1 text-gray-700 dark:text-zinc-300">Salt (64 hex chars)</label>
        <input
          type="text"
          value={saltHex}
          onChange={e => setSaltHex(e.target.value.trim().toLowerCase())}
          className="w-full px-3 py-2 border rounded border-gray-200 dark:border-zinc-600 bg-white dark:bg-zinc-700 font-mono text-sm text-gray-800 dark:text-zinc-200"
          placeholder="32-byte hex salt from your commit"
        />
        {saved && (
          <p className="text-xs text-gray-400 dark:text-zinc-500 mt-1">Loaded from local storage.</p>
        )}
      </div>

      <div className="flex gap-3">
        <button onClick={onClose} disabled={isSubmitting}
          className="flex-1 px-4 py-2 border border-gray-200 dark:border-zinc-600 rounded hover:bg-gray-50 dark:hover:bg-zinc-700 text-sm text-gray-700 dark:text-zinc-300">
          Cancel
        </button>
        <button
          onClick={handleReveal}
          disabled={isSubmitting || !candidate || saltHex.length !== 64}
          className="flex-1 px-4 py-2 bg-orange-500 text-white rounded hover:bg-orange-600 disabled:bg-gray-300 dark:disabled:bg-zinc-600 disabled:cursor-not-allowed text-sm"
        >
          {isSubmitting ? 'Revealing...' : 'Reveal Vote'}
        </button>
      </div>
    </Modal>
  );
}
