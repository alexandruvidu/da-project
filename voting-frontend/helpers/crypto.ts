import { keccak_256 } from '@noble/hashes/sha3';

/** Generate a random 32-byte salt for the commit phase. */
export function generateSalt(): Uint8Array {
  const salt = new Uint8Array(32);
  crypto.getRandomValues(salt);
  return salt;
}

/**
 * Compute commitment = keccak256(utf8(candidate) || salt).
 * Must match the on-chain verification in revealVote.
 */
export function computeCommitment(candidate: string, salt: Uint8Array): Uint8Array {
  const candidateBytes = new TextEncoder().encode(candidate);
  const input = new Uint8Array(candidateBytes.length + salt.length);
  input.set(candidateBytes, 0);
  input.set(salt, candidateBytes.length);
  return keccak_256(input);
}

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes)
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}

export function fromHex(hex: string): Uint8Array {
  const clean = hex.replace(/^0x/i, '');
  if (clean.length % 2 !== 0) throw new Error('Odd-length hex string');
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

const STORAGE_PREFIX = 'voting_commit_';

interface CommitData {
  candidate: string;
  saltHex: string;
}

export function saveCommit(electionId: number, address: string, data: CommitData): void {
  localStorage.setItem(`${STORAGE_PREFIX}${electionId}_${address}`, JSON.stringify(data));
}

export function loadCommit(electionId: number, address: string): CommitData | null {
  const raw = localStorage.getItem(`${STORAGE_PREFIX}${electionId}_${address}`);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as CommitData;
  } catch {
    return null;
  }
}

export function clearCommit(electionId: number, address: string): void {
  localStorage.removeItem(`${STORAGE_PREFIX}${electionId}_${address}`);
}
