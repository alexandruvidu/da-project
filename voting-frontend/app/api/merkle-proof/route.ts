import { NextRequest, NextResponse } from 'next/server';
import { readFile } from 'node:fs/promises';
import path from 'node:path';

interface MerkleProofFile {
  electionId: number;
  proofs: Record<string, string[]>;
}

const FLASK_API_URL = process.env.MERKLE_API_URL ?? 'http://localhost:5001';

const ROOT_DIR = path.resolve(process.cwd(), '..');
const PROOF_CANDIDATES = [
  path.join(ROOT_DIR, 'merkle-service', 'output', 'merkle-proofs.json'),
  path.join(ROOT_DIR, 'merkle-service', 'merkle-proofs.json'),
];

async function tryFlaskApi(address: string, electionId: number): Promise<{ proof: string[] } | null> {
  try {
    const url = `${FLASK_API_URL}/proof?address=${encodeURIComponent(address)}&electionId=${electionId}`;
    const res = await fetch(url, { signal: AbortSignal.timeout(3000) });
    if (!res.ok) {
      if (res.status === 404) return null;
      throw new Error(`Flask API returned ${res.status}`);
    }
    return (await res.json()) as { proof: string[] };
  } catch {
    return null;
  }
}

async function loadProofFile(): Promise<MerkleProofFile> {
  let lastError: unknown = null;

  for (const filePath of PROOF_CANDIDATES) {
    try {
      const raw = await readFile(filePath, 'utf-8');
      return JSON.parse(raw) as MerkleProofFile;
    } catch (error) {
      lastError = error;
    }
  }

  throw lastError ?? new Error('Merkle proof file not found');
}

export async function GET(request: NextRequest) {
  const { searchParams } = new URL(request.url);
  const address = searchParams.get('address')?.trim().toLowerCase();
  const electionId = Number(searchParams.get('electionId'));

  if (!address || !Number.isInteger(electionId) || electionId <= 0) {
    return NextResponse.json(
      { error: 'address and positive integer electionId are required' },
      { status: 400 },
    );
  }

  const flaskResult = await tryFlaskApi(address, electionId);
  if (flaskResult) {
    return NextResponse.json({ proof: flaskResult.proof });
  }

  try {
    const data = await loadProofFile();
    if (data.electionId !== electionId) {
      return NextResponse.json(
        { error: `Proof file is for election ${data.electionId}, not ${electionId}` },
        { status: 404 },
      );
    }

    const proof = data.proofs[address];
    if (!proof) {
      return NextResponse.json(
        { error: 'No proof found for this address' },
        { status: 404 },
      );
    }

    return NextResponse.json({ proof });
  } catch (error) {
    return NextResponse.json(
      { error: error instanceof Error ? error.message : 'Failed to load proof file' },
      { status: 500 },
    );
  }
}
