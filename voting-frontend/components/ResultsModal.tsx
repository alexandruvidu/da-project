'use client';

import { Election } from '@/types/election';
import { useGetElectionResults } from '@/hooks/useElections';
import { Modal } from './Modal';

interface ResultsModalProps {
  election: Election;
  onClose: () => void;
}

export function ResultsModal({ election, onClose }: ResultsModalProps) {
  const { results, loading } = useGetElectionResults(election.id);

  const sortedResults = [...results].sort((a, b) => b.votes - a.votes);
  const totalVotes = results.reduce((sum, r) => sum + r.votes, 0);

  return (
    <Modal title={`Results: ${election.name}`} onClose={onClose} maxWidth="max-w-lg">
      {loading ? (
        <div className="flex justify-center py-8">
          <div className="animate-spin rounded-full h-8 w-8 border-b-2 border-blue-600"></div>
        </div>
      ) : (
        <>
          <p className="text-sm text-gray-500 dark:text-zinc-400 mb-4">
            Total votes: <span className="font-semibold text-gray-700 dark:text-zinc-200">{totalVotes}</span>
          </p>

          <div className="space-y-3">
            {sortedResults.map((result, index) => {
              const percentage = totalVotes > 0 ? (result.votes / totalVotes) * 100 : 0;
              const isWinner = index === 0 && totalVotes > 0;

              return (
                <div
                  key={result.candidate}
                  className={`p-3 border rounded ${
                    isWinner
                      ? 'border-yellow-300 bg-yellow-50 dark:border-yellow-700 dark:bg-yellow-900/20'
                      : 'border-gray-200 dark:border-zinc-700'
                  }`}
                >
                  <div className="flex justify-between items-center mb-1.5">
                    <span className="font-medium text-gray-800 dark:text-zinc-200">
                      {result.candidate}
                    </span>
                    <span className="font-semibold text-gray-900 dark:text-zinc-100">{result.votes}</span>
                  </div>

                  <div
                    className="w-full h-5 bg-gray-100 dark:bg-zinc-700 rounded overflow-hidden relative"
                    role="progressbar"
                    aria-valuenow={percentage}
                    aria-valuemin={0}
                    aria-valuemax={100}
                  >
                    <div
                      className={`h-full ${isWinner ? 'bg-yellow-400' : 'bg-blue-400'}`}
                      style={{ width: `${percentage}%` }}
                    />
                    <span className="absolute inset-0 flex items-center justify-center text-xs font-medium text-gray-700 dark:text-zinc-200">
                      {percentage.toFixed(1)}%
                    </span>
                  </div>
                </div>
              );
            })}
          </div>

          <button
            onClick={onClose}
            className="mt-5 w-full px-4 py-2 bg-gray-100 dark:bg-zinc-700 text-gray-700 dark:text-zinc-300 rounded hover:bg-gray-200 dark:hover:bg-zinc-600 text-sm"
          >
            Close
          </button>
        </>
      )}
    </Modal>
  );
}
