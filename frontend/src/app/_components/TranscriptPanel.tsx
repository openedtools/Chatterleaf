import { VirtualizedTranscriptView } from '@/components/VirtualizedTranscriptView';
import { PermissionWarning } from '@/components/PermissionWarning';
import { Button } from '@/components/ui/button';
import { ButtonGroup } from '@/components/ui/button-group';
import { Copy, GlobeIcon } from 'lucide-react';
import { useTranscripts } from '@/contexts/TranscriptContext';
import { useConfig } from '@/contexts/ConfigContext';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { usePermissionCheck } from '@/hooks/usePermissionCheck';
import { ModalType } from '@/hooks/useModalState';
import { useIsLinux } from '@/hooks/usePlatform';
import { useEffect, useMemo } from 'react';
import { useLivePreview } from '@/lib/livePreview';
import { SPEECH_MODEL_LOADING_NOTE, useSpeechModelLoading } from '@/lib/speechModelLoading';
import { RecordingStatusBar } from '@/components/RecordingStatusBar';
import { HideTranscriptButton } from '@/components/MeetingDetails/useSplitLayout';

/** How far above the end the transcript may be and still follow the newest words: the space kept
 *  for the floating controls (pb-48, 12rem) plus a line. */
const FOLLOW_SLACK_PX = 260;

/**
 * TranscriptPanel Component
 *
 * Displays transcript content with controls for copying and language settings.
 * Uses TranscriptContext, ConfigContext, and RecordingStateContext internally.
 */

interface TranscriptPanelProps {
  // indicates stop-processing state for transcripts; derived from backend statuses.
  isProcessingStop: boolean;
  isStopping: boolean;
  showModal: (name: ModalType, message?: string) => void;
}

export function TranscriptPanel({
  isProcessingStop,
  isStopping,
  showModal
}: TranscriptPanelProps) {
  // Contexts
  const { transcripts, transcriptContainerRef, copyTranscript } = useTranscripts();
  const { transcriptModelConfig } = useConfig();
  const { isRecording, isPaused } = useRecordingState();
  const { checkPermissions, isChecking, hasSystemAudio, hasMicrophone } = usePermissionCheck();
  const isLinux = useIsLinux();
  const livePreview = useLivePreview(isRecording);
  const modelLoading = useSpeechModelLoading(isRecording);

  // While recording, keep the newest words in view above the floating controls. The transcript
  // grows as lines arrive and as the last line is typed, so follow the bottom whenever the person
  // has not scrolled up (within the space reserved for the controls).
  useEffect(() => {
    const panel = transcriptContainerRef.current;
    const body = panel?.querySelector<HTMLElement>('[data-transcript-body]');
    if (!panel || !body || !isRecording) return;
    let following = true;
    // Only the person stops the following. When the list switches to its virtualized form the
    // content shrinks for a moment and the browser moves the scroll to the top by itself; with the
    // taller recording header (PAD11) that came before any line reached the bottom.
    let touchedAt = -Infinity;
    const touched = () => { touchedAt = performance.now(); };
    const onScroll = () => {
      const atEnd = panel.scrollHeight - panel.scrollTop - panel.clientHeight <= FOLLOW_SLACK_PX;
      if (atEnd || performance.now() - touchedAt < 1000) following = atEnd;
      else if (following) panel.scrollTop = panel.scrollHeight;
    };
    const follow = () => {
      if (following) panel.scrollTop = panel.scrollHeight;
    };
    const inputs = ['wheel', 'touchstart', 'keydown', 'pointerdown'] as const;
    for (const e of inputs) panel.addEventListener(e, touched, { passive: true });
    panel.addEventListener('scroll', onScroll, { passive: true });
    const observer = new ResizeObserver(follow);
    observer.observe(body);
    follow();
    return () => {
      for (const e of inputs) panel.removeEventListener(e, touched);
      panel.removeEventListener('scroll', onScroll);
      observer.disconnect();
    };
  }, [isRecording, transcriptContainerRef]);

  // Convert transcripts to segments for virtualized view
  const segments = useMemo(() =>
    transcripts.map(t => ({
      id: t.id,
      timestamp: t.audio_start_time ?? 0,
      endTime: t.audio_end_time,
      text: t.text,
      confidence: t.confidence,
    })),
    [transcripts]
  );

  return (
    <div ref={transcriptContainerRef} className={`w-full border-line bg-paper flex flex-col overflow-y-auto ${isRecording ? 'border-r' : ''}`}>
      {/* Title area - Sticky header */}
      {/* While recording it also holds the line into the leaf, "Recording" or "Paused" and the time (PAD11) */}
      <div className={`sticky top-0 z-10 border-line ${isRecording || transcripts.length > 0 ? 'bg-paper' : ''}`}>
        <div className="flex flex-col space-y-3 p-4">
          <div className="flex  flex-col space-y-2">
            <div className="flex items-center gap-2">
              <HideTranscriptButton />
              <div className="flex min-w-0 flex-1 justify-center">
              <ButtonGroup>
                {transcripts?.length > 0 && (
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={copyTranscript}
                    title="Copy Transcript"
                  >
                    <Copy />
                    <span className='hidden md:inline'>
                      Copy
                    </span>
                  </Button>
                )}
                {transcriptModelConfig.provider === "localWhisper" &&
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => showModal('languageSettings')}
                    title="Language"
                  >
                    <GlobeIcon />
                    <span className='hidden md:inline'>
                      Language
                    </span>
                  </Button>
                }
              </ButtonGroup>
              </div>
            </div>
          </div>
        </div>
        {isRecording && <RecordingStatusBar isPaused={isPaused} leafLine />}
        {/* The first recording after an update starts at once while the speech model loads */}
        {isRecording && modelLoading && (
          <p role="status" data-speech-model-loading className="mx-auto max-w-md px-4 pb-3 text-center text-xs text-ink-muted">
            {SPEECH_MODEL_LOADING_NOTE}
          </p>
        )}
      </div>

      {/* Permission Warning - Not needed on Linux */}
      {!isRecording && !isChecking && !isLinux && (
        <div className="flex justify-center px-4 pt-4">
          <PermissionWarning
            hasMicrophone={hasMicrophone}
            hasSystemAudio={hasSystemAudio}
            onRecheck={checkPermissions}
            isRechecking={isChecking}
          />
        </div>
      )}

      {/* Transcript content */}
      {/* While recording the controls float over the bottom, so the newest line scrolls to rest above them */}
      <div data-transcript-body className={isRecording ? 'pb-48' : 'pb-20'}>
        <div className="flex justify-center">
          <div className="w-2/3 max-w-[750px]">
            <VirtualizedTranscriptView
              segments={segments}
              isRecording={isRecording}
              isPaused={isPaused}
              isProcessing={isProcessingStop}
              isStopping={isStopping}
              enableStreaming={isRecording}
              livePreview={livePreview}
              modelLoading={modelLoading}
              showConfidence={true}
            />
          </div>
        </div>
      </div>
    </div>
  );
}
