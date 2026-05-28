import { NextRequest, NextResponse } from 'next/server';

const FLASK_API_URL = process.env.MERKLE_API_URL ?? 'http://localhost:5001';

export async function GET(request: NextRequest) {
  const { searchParams } = new URL(request.url);
  const electionId = Number(searchParams.get('electionId'));

  if (!Number.isInteger(electionId) || electionId <= 0) {
    return NextResponse.json(
      { error: 'positive integer electionId is required' },
      { status: 400 },
    );
  }

  try {
    const url = `${FLASK_API_URL}/root?electionId=${electionId}`;
    const res = await fetch(url, { signal: AbortSignal.timeout(5000) });

    if (!res.ok) {
      const body = await res.json().catch(() => ({}));
      return NextResponse.json(
        { error: body.error ?? `Merkle service returned ${res.status}` },
        { status: res.status },
      );
    }

    const data = (await res.json()) as { root: string; electionId: number; addressCount: number };
    return NextResponse.json(data);
  } catch {
    return NextResponse.json(
      { error: 'Merkle service unreachable. Is api_server.py running?' },
      { status: 502 },
    );
  }
}
