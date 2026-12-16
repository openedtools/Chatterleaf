import React, { useEffect, useId, useRef } from 'react';

interface ConfirmationModalProps {
  onConfirm: () => void;
  onCancel: () => void;
  text: string;
  isOpen: boolean;
}

export function ConfirmationModal({ onConfirm, onCancel, text, isOpen }: ConfirmationModalProps) {
  const id = useId();
  const cancel = useRef<HTMLButtonElement>(null);
  const confirm = useRef<HTMLButtonElement>(null);

  // The keyboard starts on the safe choice, stays inside, and goes back where it was
  useEffect(() => {
    if (!isOpen) return;
    const before = document.activeElement as HTMLElement | null;
    cancel.current?.focus();
    return () => before?.focus?.();
  }, [isOpen]);

  if (!isOpen) return null;

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') onCancel();
    if (e.key === 'Tab') {
      e.preventDefault();
      (document.activeElement === cancel.current ? confirm : cancel).current?.focus();
    }
  };

  return (
    <div onKeyDown={onKeyDown} role="alertdialog" aria-modal="true" aria-labelledby={`${id}-title`} aria-describedby={`${id}-text`} className="fixed inset-0 bg-scrim bg-opacity-50 flex items-center justify-center z-50">
      <div className="bg-paper rounded-lg p-6 max-w-md w-full mx-4">
        <h2 id={`${id}-title`} className="text-xl font-semibold mb-4">Confirm Delete</h2>
        <p id={`${id}-text`} className="text-ink-muted mb-6 break-words">{text}</p>
        <div className="flex justify-end space-x-4">
          <button
            ref={cancel}
            onClick={onCancel}
            className="px-4 py-2 text-ink-muted hover:bg-surface-hover rounded-md transition-colors"
          >
            Cancel
          </button>
          <button
            ref={confirm}
            onClick={onConfirm}
            className="px-4 py-2 bg-danger text-on-accent hover:bg-danger/90 rounded-md transition-colors"
          >
            Delete
          </button>
        </div>
      </div>
    </div>
  );
}
