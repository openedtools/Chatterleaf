'use client';

import { useRecordingState } from '@/contexts/RecordingStateContext';
import { RecordingHeading, VoiceBands } from './RecordingPaper';

interface RecordingStatusBarProps {
  isPaused?: boolean;
  /** The torn voice bands above the heading (the live transcript has them; plan PAD11) */
  bands?: boolean;
}

/** While recording: the voice bands, "Recording" or "Paused", and the recorded time (plan PAD11). */
export const RecordingStatusBar: React.FC<RecordingStatusBarProps> = ({ isPaused = false, bands = false }) => {
  // Recorded time from the backend-synced context (seconds, pauses left out; polled every 500 ms)
  const { activeDuration } = useRecordingState();
  return (
    <div data-testid="recording-status" className="flex flex-col items-center pb-3">
      {bands && <VoiceBands paused={isPaused} />}
      <RecordingHeading paused={isPaused} seconds={activeDuration ?? 0} />
    </div>
  );
};
