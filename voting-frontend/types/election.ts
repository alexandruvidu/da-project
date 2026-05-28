export interface Election {
  id: number;
  name: string;
  start_time: number;
  commit_end_time: number;
  end_time: number;
  candidates: string[];
  merkle_root?: string;
}

export interface ElectionResult {
  candidate: string;
  votes: number;
}

export enum ElectionStatus {
  UPCOMING = 'upcoming',
  COMMIT = 'commit',
  REVEAL = 'reveal',
  ENDED = 'ended',
}

export function getElectionStatus(election: Election): ElectionStatus {
  const now = Math.floor(Date.now() / 1000);

  if (now < election.start_time) return ElectionStatus.UPCOMING;
  if (now > election.end_time) return ElectionStatus.ENDED;
  if (now <= election.commit_end_time) return ElectionStatus.COMMIT;
  return ElectionStatus.REVEAL;
}

export function isActivePhase(status: ElectionStatus): boolean {
  return status === ElectionStatus.COMMIT || status === ElectionStatus.REVEAL;
}
