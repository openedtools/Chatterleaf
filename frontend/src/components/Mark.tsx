import { LEAF, WAVE, WAVE_WIDTH } from '@/lib/mark.generated';
import { useId } from 'react';

/**
 * The app's mark. Its sound wave moves gently while `moving` (a recording is running); it stays
 * still for anyone who asks their computer for less motion. Decorative, so hidden from readers.
 */
export function Mark({ size, moving = false }: { size: number; moving?: boolean }) {
  const id = useId();
  return (
    <svg viewBox="28 22 456 456" width={size} height={size} aria-hidden="true" data-testid="mark" data-moving={moving}>
      <mask id={id} maskUnits="userSpaceOnUse" x="0" y="0" width="512" height="512">
        <rect width="512" height="512" fill="white" />
        <path d={WAVE} fill="none" stroke="black" strokeWidth={WAVE_WIDTH} strokeLinecap="round" strokeLinejoin="round" className={moving ? 'mark-wave' : undefined} />
      </mask>
      <path d={LEAF} fill="rgb(var(--mark))" mask={`url(#${id})`} />
    </svg>
  );
}
