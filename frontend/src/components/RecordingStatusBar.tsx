'use client';

import { useRecordingState } from '@/contexts/RecordingStateContext';
import { LeafLine, RecordingHeading } from './RecordingPaper';

interface RecordingStatusBarProps {
  isPaused?: boolean;
  /** The line into the leaf above the heading, which shows the microphone hears a voice (the live transcript has it; plan PAD11) */
  leafLine?: boolean;
}

/** While recording: the line into the leaf, "Recording" or "Paused", and the recorded time (plan PAD11). */
export const RecordingStatusBar: React.FC<RecordingStatusBarProps> = ({ isPaused = false, leafLine = false }) => {
  // Recorded time from the backend-synced context (seconds, pauses left out; polled every 500 ms)
  const { activeDuration } = useRecordingState();
  return (
    <div data-testid="recording-status" className="flex flex-col items-center pb-3">
      {leafLine && <LeafLine paused={isPaused} />}
      <RecordingHeading paused={isPaused} seconds={activeDuration ?? 0} />
    </div>
  );
};
