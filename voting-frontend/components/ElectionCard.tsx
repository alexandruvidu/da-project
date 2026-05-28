'use client';

import { Election, ElectionStatus, getElectionStatus } from '@/types/election';

interface ElectionCardProps {
  election: Election;
  isOrganizer: boolean | null;
  organizerLoading: boolean;
  onCommit: (election: Election) => void;
  onReveal: (election: Election) => void;
  onViewResults: (election: Election) => void;
}

const statusStyles: Record<ElectionStatus, { label: string; cls: string }> = {
  [ElectionStatus.UPCOMING]: { label: 'Upcoming', cls: 'bg-blue-100 text-blue-700 dark:bg-blue-900/40 dark:text-blue-300' },
  [ElectionStatus.COMMIT]: { label: 'Commit Phase', cls: 'bg-teal-100 text-teal-700 dark:bg-teal-900/40 dark:text-teal-300' },
  [ElectionStatus.REVEAL]: { label: 'Reveal Phase', cls: 'bg-orange-100 text-orange-700 dark:bg-orange-900/40 dark:text-orange-300' },
  [ElectionStatus.ENDED]: { label: 'Ended', cls: 'bg-gray-100 text-gray-600 dark:bg-zinc-700 dark:text-zinc-400' },
};

export function ElectionCard({
  election,
  isOrganizer,
  organizerLoading: loading,
  onCommit,
  onReveal,
  onViewResults,
}: ElectionCardProps) {
  const status = getElectionStatus(election);
  const { label: statusLabel, cls: statusCls } = statusStyles[status];

  const formatDate = (ts: number) => new Date(ts * 1000).toLocaleString();

  return (
    <div className="border border-gray-200 dark:border-zinc-700 rounded-lg p-5 bg-white dark:bg-zinc-800 hover:shadow-md transition-shadow">
      <div className="flex justify-between items-start mb-3">
        <div>
          <h3 className="text-lg font-semibold text-gray-900 dark:text-zinc-100">{election.name}</h3>
          {!loading && isOrganizer && (
            <span className="text-xs text-purple-600 dark:text-purple-400 font-medium">Organizer</span>
          )}
        </div>
        <span className={`px-3 py-1 rounded-full text-xs font-medium ${statusCls}`}>
          {statusLabel}
        </span>
      </div>

      <div className="text-sm text-gray-500 dark:text-zinc-400 space-y-1 mb-4">
        <p>ID: <span className="font-mono">{election.id}</span></p>
        <p>Start: {formatDate(election.start_time)}</p>
        <p>Commit deadline: {formatDate(election.commit_end_time)}</p>
        <p>Reveal deadline: {formatDate(election.end_time)}</p>
      </div>

      <div className="flex gap-2">
        {status === ElectionStatus.UPCOMING && (
          <button disabled className="flex-1 px-4 py-2 bg-gray-100 dark:bg-zinc-700 text-gray-400 dark:text-zinc-500 rounded text-sm cursor-not-allowed">
            Not Started
          </button>
        )}
        {!isOrganizer && status === ElectionStatus.COMMIT && (
          <button
            onClick={() => onCommit(election)}
            className="flex-1 px-4 py-2 bg-teal-600 text-white rounded text-sm hover:bg-teal-700 transition-colors"
          >
            Commit Vote
          </button>
        )}
        {!isOrganizer && status === ElectionStatus.REVEAL && (
          <button
            onClick={() => onReveal(election)}
            className="flex-1 px-4 py-2 bg-orange-500 text-white rounded text-sm hover:bg-orange-600 transition-colors"
          >
            Reveal Vote
          </button>
        )}
        {status === ElectionStatus.ENDED && (
          <button
            onClick={() => onViewResults(election)}
            className="flex-1 px-4 py-2 bg-purple-600 text-white rounded text-sm hover:bg-purple-700 transition-colors"
          >
            View Results
          </button>
        )}
      </div>
    </div>
  );
}
