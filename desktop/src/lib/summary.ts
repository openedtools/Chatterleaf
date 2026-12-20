// How a summary being written changes what the meeting page shows, one core event at a time.
// Kept apart from the component so it can be tested without a window.

import type { DecisionTime, SummaryEvent } from './types';

export type Phase = 'idle' | 'starting' | 'reading' | 'writing' | 'failed';

export type WriterState = {
  phase: Phase;
  /** The saved summary */
  text: string | null;
  /** What the model has written so far */
  live: string;
  step: string | null;
  problem: string | null;
  times: DecisionTime[];
};

/** Pure state change for one event, so it can be tested without a window */
export function apply(state: WriterState, e: SummaryEvent): WriterState {
  switch (e.state) {
    case 'reading':
      return { ...state, phase: 'reading', step: `Reading part ${e.part} of ${e.parts}`, problem: null };
    case 'writing':
      return { ...state, phase: 'writing', step: null, live: '', problem: null };
    case 'text':
      return { ...state, phase: 'writing', live: state.live + (e.text ?? '') };
    case 'done':
      return { ...state, phase: 'idle', text: e.text ?? state.live, live: '', step: null, times: e.decision_times ?? [] };
    case 'failed':
      return { ...state, phase: 'failed', live: '', step: null, problem: e.message ?? 'The summary could not be written.' };
    case 'cancelled':
      return { ...state, phase: 'idle', live: '', step: null };
    default:
      return state;
  }
}

