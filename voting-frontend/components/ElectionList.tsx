'use client';

import { useMemo } from 'react';
import { Election, ElectionStatus, getElectionStatus, isActivePhase } from '@/types/election';
import { ElectionCard } from './ElectionCard';

interface ElectionListProps {
  elections: Election[];
  loading: boolean;
  isOrganizer: boolean | null;
  organizerLoading: boolean;
  onCommit: (election: Election) => void;
  onReveal: (election: Election) => void;
  onViewResults: (election: Election) => void;
}

export function ElectionList({
  elections,
  loading,
  isOrganizer,
  organizerLoading,
  onCommit,
  onReveal,
  onViewResults,
}: ElectionListProps) {
  if (loading) {
    return (
      <div className="flex justify-center py-12">
        <div className="animate-spin rounded-full h-8 w-8 border-b-2 border-blue-600"></div>
      </div>
    );
  }

  if (elections.length === 0) {
    return (
      <p className="text-center py-12 text-gray-400 dark:text-zinc-500">
        No elections yet.
      </p>
    );
  }

  const { active: activeElections, upcoming: upcomingElections, past: pastElections } = useMemo(() => {
    const groups: { active: Election[]; upcoming: Election[]; past: Election[] } = { active: [], upcoming: [], past: [] };
    for (const e of elections) {
      const s = getElectionStatus(e);
      if (isActivePhase(s)) groups.active.push(e);
      else if (s === ElectionStatus.UPCOMING) groups.upcoming.push(e);
      else groups.past.push(e);
    }
    return groups;
  }, [elections]);

  const cardProps = (election: Election) => ({
    election,
    isOrganizer,
    organizerLoading,
    onCommit,
    onReveal,
    onViewResults,
  });

  return (
    <div className="space-y-8">
      {activeElections.length > 0 && (
        <section>
          <h3 className="text-lg font-semibold mb-3 text-green-700 dark:text-green-400">Active</h3>
          <div className="grid gap-4 md:grid-cols-2 lg:grid-cols-3">
            {activeElections.map(e => <ElectionCard key={e.id} {...cardProps(e)} />)}
          </div>
        </section>
      )}

      {upcomingElections.length > 0 && (
        <section>
          <h3 className="text-lg font-semibold mb-3 text-blue-700 dark:text-blue-400">Upcoming</h3>
          <div className="grid gap-4 md:grid-cols-2 lg:grid-cols-3">
            {upcomingElections.map(e => <ElectionCard key={e.id} {...cardProps(e)} />)}
          </div>
        </section>
      )}

      {pastElections.length > 0 && (
        <section>
          <h3 className="text-lg font-semibold mb-3 text-gray-500 dark:text-zinc-400">Past</h3>
          <div className="grid gap-4 md:grid-cols-2 lg:grid-cols-3">
            {pastElections.map(e => <ElectionCard key={e.id} {...cardProps(e)} />)}
          </div>
        </section>
      )}
    </div>
  );
}
