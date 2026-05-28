'use client';

import { useEffect, useRef, useState } from 'react';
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
  computeCommitment,
  generateSalt,
  saveCommit,
  toHex,
} from '@/helpers/crypto';
import { Election } from '@/types/election';
import { Modal } from './Modal';

interface CommitVoteModalProps {
  election: Election;
  onClose: () => void;
  onSuccess: () => void;
}

export function CommitVoteModal({ election, onClose, onSuccess }: CommitVoteModalProps) {
  const { address } = useGetAccountInfo();
  const { network } = useGetNetworkConfig();

  const [selectedCandidate, setSelectedCandidate] = useState('');
  const [proofInput, setProofInput] = useState('');
  const [proofStatus, setProofStatus] = useState<string | null>(null);
  const [isLoadingProof, setIsLoadingProof] = useState(false);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [manualOverride, setManualOverride] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [successMsg, setSuccessMsg] = useState<string | null>(null);
  const fetchedRef = useRef(false);

  useEffect(() => {
    if (!address || fetchedRef.current) return;
    fetchedRef.current = true;

    setIsLoadingProof(true);
    setProofStatus('Looking up eligibility proof...');

    fetch(`/api/merkle-proof?electionId=${election.id}&address=${encodeURIComponent(address)}`)
      .then(async (res) => {
        if (!res.ok) {
          setProofStatus('No proof found — paste your proof manually or check your wallet address.');
          return;
        }
        const data = (await res.json()) as { proof?: string[] };
        if (!Array.isArray(data.proof)) {
          setProofStatus('Invalid proof response from server.');
          return;
        }
        const proof = data.proof.map(item => String(item).replace(/^0x/i, '').toLowerCase());
        setProofInput(JSON.stringify(proof));
        setProofStatus(`Proof loaded automatically (${proof.length} nodes).`);
      })
      .catch(() => {
        setProofStatus('Could not reach proof server — paste your proof manually.');
      })
      .finally(() => setIsLoadingProof(false));
  }, [address, election.id]);

  const parseProof = (): string[] => {
    const trimmed = proofInput.trim();
    if (!trimmed) return [];
    try {
      if (trimmed.startsWith('[')) {
        const parsed = JSON.parse(trimmed);
        if (!Array.isArray(parsed)) throw new Error('Proof must be a JSON array');
        return parsed.map(p => String(p).replace(/^0x/i, '').toLowerCase());
      }
    } catch (err) {
      throw new Error(`Invalid proof JSON: ${err instanceof Error ? err.message : 'unknown'}`);
    }
    return trimmed
      .split(/[,\n]/)
      .map(item => item.trim().replace(/^0x/i, '').toLowerCase())
      .filter(item => item.length > 0);
  };

  const handleCommit = async () => {
    setFormError(null);
    setSuccessMsg(null);

    if (!selectedCandidate) {
      setFormError('Please select a candidate.');
      return;
    }

    let proof: string[];
    try {
      proof = parseProof();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Invalid proof');
      return;
    }

    if (proof.length === 0) {
      setFormError('No eligibility proof available. Make sure the Merkle service is running or paste your proof manually.');
      return;
    }

    const invalidNode = proof.find(n => !/^[0-9a-f]{64}$/.test(n));
    if (invalidNode) {
      setFormError(`Invalid proof node: ${invalidNode}. Each node must be 32-byte hex.`);
      return;
    }

    setIsSubmitting(true);
    try {
      const salt = generateSalt();
      const commitment = computeCommitment(selectedCandidate, salt);

      saveCommit(election.id, address, {
        candidate: selectedCandidate,
        saltHex: toHex(salt),
      });

      const abi = AbiRegistry.create(votingAppAbi);
      const scFactory = new SmartContractTransactionsFactory({
        config: new TransactionsFactoryConfig({ chainID: network.chainId }),
        abi,
      });

      const transaction = await scFactory.createTransactionForExecute(
        new Address(address),
        {
          contract: new Address(contractAddress),
          function: 'commitVote',
          gasLimit: 70_000_000n,
          arguments: [
            BigInt(election.id),
            Buffer.from(toHex(commitment), 'hex'),
            ...proof.map(n => Buffer.from(n, 'hex')),
          ],
        }
      );

      await signAndSendTransactions({
        transactions: [transaction],
        transactionsDisplayInfo: {
          processingMessage: 'Submitting commitment...',
          errorMessage: 'Error submitting commitment',
          successMessage: 'Commitment submitted!',
        },
      });

      setSuccessMsg('Commitment submitted. Remember to reveal your vote during the reveal phase.');
      onSuccess();
      setTimeout(onClose, 2000);
    } catch (error) {
      console.error('Commit error:', error);
      setFormError(`Failed to commit: ${error instanceof Error ? error.message : 'Unknown error'}`);
    } finally {
      setIsSubmitting(false);
    }
  };

  const commitDeadline = election.commit_end_time
    ? new Date(election.commit_end_time * 1000).toLocaleString()
    : '';

  return (
    <Modal title={`Commit Vote — ${election.name}`} onClose={onClose}>
      {commitDeadline && (
        <p className="text-sm text-gray-500 dark:text-zinc-400 mb-4">
          Commit deadline: {commitDeadline}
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

      <div className="mb-4">
        <p className="text-sm font-medium mb-2 text-gray-700 dark:text-zinc-300">Select candidate</p>
        <div className="space-y-2">
          {election.candidates.map(c => (
            <label
              key={c}
              className={`block p-3 border rounded cursor-pointer transition-colors ${
                selectedCandidate === c
                  ? 'border-teal-500 bg-teal-50 dark:bg-teal-900/30'
                  : 'border-gray-200 dark:border-zinc-600 hover:border-gray-300 dark:hover:border-zinc-500'
              }`}
            >
              <input
                type="radio"
                name="candidate"
                value={c}
                checked={selectedCandidate === c}
                onChange={e => setSelectedCandidate(e.target.value)}
                className="mr-3"
              />
              <span className="text-gray-800 dark:text-zinc-200">{c}</span>
            </label>
          ))}
        </div>
      </div>

      <div className="mb-5">
        <div className="flex items-center justify-between mb-1">
          <label className="text-sm font-medium text-gray-700 dark:text-zinc-300">Eligibility Proof</label>
          {!manualOverride && proofInput && (
            <button
              type="button"
              onClick={() => setManualOverride(true)}
              className="text-xs text-gray-400 hover:text-gray-600 dark:hover:text-zinc-300"
            >
              Edit manually
            </button>
          )}
        </div>
        {isLoadingProof ? (
          <div className="w-full px-3 py-4 border rounded text-sm text-center border-gray-200 dark:border-zinc-600 bg-gray-50 dark:bg-zinc-700 text-gray-500 dark:text-zinc-400">
            Loading proof...
          </div>
        ) : manualOverride || !proofInput ? (
          <textarea
            value={proofInput}
            onChange={e => {
              setProofInput(e.target.value);
              setProofStatus(null);
            }}
            rows={3}
            className="w-full px-3 py-2 border rounded text-sm font-mono border-gray-200 dark:border-zinc-600 bg-white dark:bg-zinc-700 text-gray-800 dark:text-zinc-200"
            placeholder="JSON array of 32-byte hex nodes"
          />
        ) : (
          <div className="w-full px-3 py-2 border rounded text-sm font-mono border-teal-300 dark:border-teal-700 bg-teal-50 dark:bg-teal-900/20 text-teal-800 dark:text-teal-300 truncate">
            {proofInput.length > 80 ? proofInput.slice(0, 80) + '...' : proofInput}
          </div>
        )}
        {proofStatus && (
          <p className={`text-xs mt-1 ${proofInput && !manualOverride ? 'text-teal-600 dark:text-teal-400' : 'text-amber-600 dark:text-amber-400'}`}>
            {proofStatus}
          </p>
        )}
      </div>

      <div className="flex gap-3">
        <button onClick={onClose} disabled={isSubmitting}
          className="flex-1 px-4 py-2 border border-gray-200 dark:border-zinc-600 rounded hover:bg-gray-50 dark:hover:bg-zinc-700 text-sm text-gray-700 dark:text-zinc-300">
          Cancel
        </button>
        <button
          onClick={handleCommit}
          disabled={isSubmitting || !selectedCandidate}
          className="flex-1 px-4 py-2 bg-teal-600 text-white rounded hover:bg-teal-700 disabled:bg-gray-300 dark:disabled:bg-zinc-600 disabled:cursor-not-allowed text-sm"
        >
          {isSubmitting ? 'Committing...' : 'Commit Vote'}
        </button>
      </div>
    </Modal>
  );
}
