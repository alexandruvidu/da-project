'use client';

import { ReactNode } from 'react';

interface ModalProps {
  title: string;
  onClose: () => void;
  maxWidth?: string;
  children: ReactNode;
}

export function Modal({ title, onClose, maxWidth = 'max-w-md', children }: ModalProps) {
  return (
    <div
      className="fixed inset-0 bg-black/50 flex items-center justify-center p-4 z-50"
      role="dialog"
      aria-labelledby="modal-title"
    >
      <div className={`bg-white dark:bg-zinc-800 rounded-lg ${maxWidth} w-full max-h-[90vh] overflow-y-auto`}>
        <div className="p-6">
          <div className="flex justify-between items-center mb-4">
            <h2 id="modal-title" className="text-xl font-bold text-gray-900 dark:text-zinc-100">{title}</h2>
            <button
              onClick={onClose}
              aria-label="Close"
              className="text-gray-400 hover:text-gray-600 dark:hover:text-zinc-200"
            >
              &times;
            </button>
          </div>
          {children}
        </div>
      </div>
    </div>
  );
}
