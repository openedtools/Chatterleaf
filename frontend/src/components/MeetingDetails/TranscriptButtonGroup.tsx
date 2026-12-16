"use client";

import { useState, useCallback } from 'react';
import { Button } from '@/components/ui/button';
import { ButtonGroup } from '@/components/ui/button-group';
import { Copy, FolderOpen, Mic, RefreshCw, SpellCheck } from 'lucide-react';
import { useRouter } from 'next/navigation';
import { toast } from 'sonner';
import { continueRecording } from '@/lib/continueRecording';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { CheckTranscriptDialog } from './CheckTranscriptDialog';
import { RetranscribeDialog } from './RetranscribeDialog';
import { CopyOptionsMenu } from './CopyOptionsMenu';
import { useConfig } from '@/contexts/ConfigContext';
import { SpeakersMenu } from '@/components/Speakers/SpeakersMenu';
import { useNoAudioReason } from '@/hooks/useNoAudioReason';
import { useRecordedOn } from '@/lib/recordedOn';


interface TranscriptButtonGroupProps {
  transcriptCount: number;
  onCopyTranscript: () => void;
  onOpenMeetingFolder: () => Promise<void>;
  meetingId?: string;
  meetingFolderPath?: string | null;
  onRefetchTranscripts?: () => Promise<void>;
  /** The meeting was continued: Enhance would replace every part's lines from one file */
  continued?: boolean;
}


export function TranscriptButtonGroup({
  transcriptCount,
  onCopyTranscript,
  onOpenMeetingFolder,
  meetingId,
  meetingFolderPath,
  onRefetchTranscripts,
  continued = false,
}: TranscriptButtonGroupProps) {
  const { betaFeatures } = useConfig();
  const router = useRouter();
  // From another device: copying stays, everything that changes it or needs its audio goes (F-SYNC-5)
  const elsewhere = useRecordedOn() !== null;
  const recording = useRecordingState();
  const [showRetranscribeDialog, setShowRetranscribeDialog] = useState(false);
  const [showCheck, setShowCheck] = useState(false);
  // Enhance needs the audio (spec F-TO-3)
  const noAudioReason = useNoAudioReason(meetingFolderPath ? meetingId : undefined);

  const handleRetranscribeComplete = useCallback(async () => {
    // Refetch transcripts to show the updated data
    if (onRefetchTranscripts) {
      await onRefetchTranscripts();
    }
  }, [onRefetchTranscripts]);

  return (
    <div className="flex items-center justify-center w-full gap-2">
      <ButtonGroup>
        <Button
          variant="outline"
          size="sm"
          className="px-2 @[30rem]:px-3"
          onClick={() => {
            onCopyTranscript();
          }}
          disabled={transcriptCount === 0}
          title={transcriptCount === 0 ? 'No transcript available' : 'Copy Transcript'}
        >
          <Copy />
          <span className="hidden @[30rem]:inline">Copy</span>
        </Button>

        <CopyOptionsMenu />

        {!elsewhere && <Button
          size="sm"
          variant="outline"
          className="px-2 @[30rem]:px-4"
          onClick={() => {
            onOpenMeetingFolder();
          }}
          title="Open Recording Folder"
        >
          <FolderOpen className="@[30rem]:mr-2" size={18} />
          <span className="hidden @[30rem]:inline">Recording</span>
        </Button>}

        {/* Continue recording onto this meeting (2026-12-01): only one recorded here */}
        {meetingId && meetingFolderPath && !elsewhere && (
          <Button
            size="sm"
            variant="outline"
            className="px-2 @[30rem]:px-3"
            onClick={() => {
              continueRecording(meetingId, { navigate: (url) => router.push(url) }).catch((error) =>
                toast.error('Could not continue the recording', { description: String(error) }),
              );
            }}
            disabled={recording.isRecording}
            aria-label="Continue recording"
            title={recording.isRecording ? 'Another recording is running' : 'Record more onto this meeting'}
          >
            <Mic />
            <span className="hidden @[30rem]:inline">Continue</span>
          </Button>
        )}

        {meetingId && !elsewhere && (
          <Button
            size="sm"
            variant="outline"
            className="px-2 @[30rem]:px-3"
            onClick={() => setShowCheck(true)}
            disabled={transcriptCount === 0}
            title="Check the transcript for likely mistakes"
          >
            <SpellCheck />
            <span className="hidden @[30rem]:inline">Check</span>
          </Button>
        )}

        {meetingId && !elsewhere && (
          <SpeakersMenu
            meetingId={meetingId}
            meetingFolderPath={meetingFolderPath}
            onRefetchTranscripts={onRefetchTranscripts}
          />
        )}

        {betaFeatures.importAndRetranscribe && meetingId && meetingFolderPath && !continued && !elsewhere && (
          <Button
            size="sm"
            variant="outline"
            className="bg-accent-tint text-ink hover:bg-surface-hover border-accent/40 px-2 @[30rem]:px-4"
            onClick={() => {
              setShowRetranscribeDialog(true);
            }}
            disabled={!!noAudioReason}
            title={noAudioReason ?? "Retranscribe to enhance your recorded audio"}
          >
            <RefreshCw className="@[30rem]:mr-2" size={18} />
            <span className="hidden @[30rem]:inline">Enhance</span>
          </Button>
        )}
      </ButtonGroup>

      {meetingId && showCheck && (
        <CheckTranscriptDialog
          open={showCheck}
          onOpenChange={setShowCheck}
          meetingId={meetingId}
          onChanged={async () => { await onRefetchTranscripts?.(); }}
        />
      )}

      {betaFeatures.importAndRetranscribe && meetingId && meetingFolderPath && (
        <RetranscribeDialog
          open={showRetranscribeDialog}
          onOpenChange={setShowRetranscribeDialog}
          meetingId={meetingId}
          meetingFolderPath={meetingFolderPath}
          onComplete={handleRetranscribeComplete}
        />
      )}
    </div>
  );
}
