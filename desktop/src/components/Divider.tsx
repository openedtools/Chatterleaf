'use client';

// The divider between the live transcript and My notes (plan AE5b): dragged with the pointer, or
// moved with the arrow keys once focused, double-clicked to put it back; where it was left is
// kept on this computer.

import { useRef } from 'react';
import { DEFAULT_SHARE, keepShare, LEAST_SHARE, MOST_SHARE, shareAt, shareForKey } from '@/lib/divider';

export function Divider({ share, onShare }: { share: number; onShare: (n: number) => void }) {
  const self = useRef<HTMLDivElement>(null);
  const row = () => self.current?.parentElement?.getBoundingClientRect();
  return (
    <div
      ref={self}
      className="rec-divider"
      role="separator"
      aria-orientation="vertical"
      aria-label="Width of the live transcript"
      aria-valuemin={LEAST_SHARE}
      aria-valuemax={MOST_SHARE}
      aria-valuenow={share}
      tabIndex={0}
      onPointerDown={(e) => {
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={(e) => {
        if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
        const r = row();
        if (r) onShare(shareAt(e.clientX, r.left, r.width));
      }}
      onPointerUp={(e) => {
        e.currentTarget.releasePointerCapture(e.pointerId);
        keepShare(share);
      }}
      onKeyDown={(e) => {
        const next = shareForKey(share, e.key);
        if (next == null) return;
        e.preventDefault();
        onShare(next);
        keepShare(next);
      }}
      onDoubleClick={() => {
        // Back to where it starts
        onShare(DEFAULT_SHARE);
        keepShare(DEFAULT_SHARE);
      }}
    >
      <span className="rec-divider-line" />
    </div>
  );
}
