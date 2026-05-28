'use client';

import { useMemo, useState } from 'react';
import { useGetLoginInfo } from '@multiversx/sdk-dapp/out/react/loginInfo/useGetLoginInfo';
import { useGetAccountInfo } from '@multiversx/sdk-dapp/out/react/account/useGetAccountInfo';
import { UnlockPanelManager } from '@multiversx/sdk-dapp/out/managers/UnlockPanelManager';
import { getAccountProvider } from '@multiversx/sdk-dapp/out/providers/helpers/accountProvider';
import { useGetAllElections } from '@/hooks/useElections';
import { useIsOrganizer } from '@/hooks/useIsOrganizer';
import { ElectionList } from '@/components/ElectionList';
import { CreateElectionForm } from '@/components/CreateElectionForm';
import { CommitVoteModal } from '@/components/CommitVoteModal';
import { RevealVoteModal } from '@/components/RevealVoteModal';
import { ResultsModal } from '@/components/ResultsModal';
import { Election } from '@/types/election';

export default function Home() {
  const { isLoggedIn } = useGetLoginInfo();
  const { address } = useGetAccountInfo();
  const { elections, loading, refetch } = useGetAllElections();
  const { isOrganizer, loading: organizerLoading } = useIsOrganizer();

  const [showCreateForm, setShowCreateForm] = useState(false);
  const [selectedForCommit, setSelectedForCommit] = useState<Election | null>(null);
  const [selectedForReveal, setSelectedForReveal] = useState<Election | null>(null);
  const [selectedForResults, setSelectedForResults] = useState<Election | null>(null);

  const unlockPanelManager = useMemo(
    () => UnlockPanelManager.init({
      loginHandler: () => refetch(),
      onClose: async () => {}
    }),
    [refetch],
  );

  const handleLogin = () => unlockPanelManager?.openUnlockPanel();

  const handleLogout = async () => {
    const provider = getAccountProvider();
    await provider.logout();
  };

  return (
    <div className="min-h-screen bg-gray-50 dark:bg-zinc-900">
      <header className="bg-white dark:bg-zinc-800 shadow-sm border-b border-gray-200 dark:border-zinc-700 sticky top-0 z-50">
        <div className="max-w-6xl mx-auto px-4 sm:px-6 py-4">
          <div className="flex justify-between items-center">
            <div>
              <h1 className="text-2xl font-bold text-gray-900 dark:text-zinc-100">Decentralized Voting</h1>
              <p className="text-sm text-gray-500 dark:text-zinc-400 mt-0.5">MultiversX Devnet</p>
            </div>

            {isLoggedIn && (
              <div className="flex items-center gap-4">
                <p className="font-mono text-xs bg-gray-100 dark:bg-zinc-700 px-3 py-2 rounded border border-gray-200 dark:border-zinc-600 text-gray-700 dark:text-zinc-300 max-w-[200px] truncate">
                  {address}
                </p>
                <button
                  onClick={handleLogout}
                  className="px-4 py-2 bg-red-600 text-white text-sm rounded hover:bg-red-700 transition-colors"
                >
                  Logout
                </button>
              </div>
            )}
          </div>
        </div>
      </header>

      <main className="max-w-6xl mx-auto px-4 sm:px-6 py-8">
        {!isLoggedIn ? (
          <div className="flex flex-col items-center justify-center min-h-[60vh]">
            <div className="bg-white dark:bg-zinc-800 rounded-xl shadow-md p-8 max-w-sm w-full border border-gray-200 dark:border-zinc-700">
              <div className="text-center mb-6">
                <h2 className="text-2xl font-bold mb-2 text-gray-900 dark:text-zinc-100">Connect Wallet</h2>
                <p className="text-gray-500 dark:text-zinc-400 text-sm">
                  Sign in with your MultiversX wallet to vote or manage elections.
                </p>
              </div>
              <button
                onClick={handleLogin}
                className="w-full px-6 py-3 bg-blue-600 text-white rounded-lg hover:bg-blue-700 transition-colors font-medium"
              >
                Connect Wallet
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="mb-8 flex flex-col sm:flex-row justify-between items-start sm:items-center gap-4">
              <div>
                <h2 className="text-2xl font-bold text-gray-900 dark:text-zinc-100">Elections</h2>
                {organizerLoading && (
                  <p className="text-xs text-gray-400 dark:text-zinc-500 mt-1">Checking role...</p>
                )}
              </div>
              <div className="flex gap-3">
                <button
                  onClick={() => refetch()}
                  className="px-4 py-2 bg-gray-100 dark:bg-zinc-700 text-gray-700 dark:text-zinc-300 text-sm rounded-lg hover:bg-gray-200 dark:hover:bg-zinc-600 transition-colors border border-gray-200 dark:border-zinc-600"
                >
                  Refresh
                </button>
                {isOrganizer && !organizerLoading && (
                  <button
                    onClick={() => setShowCreateForm(true)}
                    className="px-4 py-2 bg-green-600 text-white text-sm rounded-lg hover:bg-green-700 transition-colors"
                  >
                    + Create Election
                  </button>
                )}
              </div>
            </div>

            <ElectionList
              elections={elections}
              loading={loading}
              isOrganizer={isOrganizer}
              organizerLoading={organizerLoading}
              onCommit={setSelectedForCommit}
              onReveal={setSelectedForReveal}
              onViewResults={setSelectedForResults}
            />
          </>
        )}
      </main>

      {showCreateForm && (
        <CreateElectionForm
          onClose={() => setShowCreateForm(false)}
          onSuccess={() => refetch()}
          nextElectionId={elections.length > 0 ? Math.max(...elections.map(e => e.id)) + 1 : 1}
        />
      )}

      {selectedForCommit && (
        <CommitVoteModal
          election={selectedForCommit}
          onClose={() => setSelectedForCommit(null)}
          onSuccess={() => refetch()}
        />
      )}

      {selectedForReveal && (
        <RevealVoteModal
          election={selectedForReveal}
          onClose={() => setSelectedForReveal(null)}
          onSuccess={() => refetch()}
        />
      )}

      {selectedForResults && (
        <ResultsModal
          election={selectedForResults}
          onClose={() => setSelectedForResults(null)}
        />
      )}
    </div>
  );
}
