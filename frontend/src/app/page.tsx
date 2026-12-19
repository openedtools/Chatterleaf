'use client';
import { currentPlace, stillThere } from '@/lib/autoNavigate';
import { RecordingHills } from '@/components/Landscape';
import { PaperHome } from '@/components/HomePaper';
import { PermissionWarning } from '@/components/PermissionWarning';
import { useIsLinux } from '@/hooks/usePlatform';
import { startError } from '@/lib/startError';
import { LibraryOffer } from '@/components/LibraryOffer';
import { invoke } from '@tauri-apps/api/core';
import { continueRecording, type ContinueInfo } from '@/lib/continueRecording';
import { requestThoughts } from '@/lib/thoughts';

import { useState, useEffect, useRef, type CSSProperties } from 'react';
import { RecordingControls } from '@/components/RecordingControls';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { usePermissionCheck } from '@/hooks/usePermissionCheck';
import { useRecordingState, RecordingStatus } from '@/contexts/RecordingStateContext';
import { useTranscripts } from '@/contexts/TranscriptContext';
import { useConfig } from '@/contexts/ConfigContext';
import { StatusOverlays } from '@/app/_components/StatusOverlays';
import { SettingsModals } from './_components/SettingsModal';
import { TranscriptPanel } from './_components/TranscriptPanel';
import { useModalState } from '@/hooks/useModalState';
import { useRecordingStateSync } from '@/hooks/useRecordingStateSync';
import { useRecordingStart } from '@/hooks/useRecordingStart';
import { useRecordingStop } from '@/hooks/useRecordingStop';
import { useTranscriptRecovery } from '@/hooks/useTranscriptRecovery';
import { TranscriptRecovery } from '@/components/TranscriptRecovery';
import { LiveNotesPanel } from '@/components/Notes/NotesPanels';
import { HideTranscriptContext, ShowTranscriptTab, SplitSeparator, useSplitLayout } from '@/components/MeetingDetails/useSplitLayout';
import { indexedDBService } from '@/services/indexedDBService';
import { toast } from 'sonner';
import { useRouter } from 'next/navigation';
import { TranscriptOnlySwitch } from '@/components/TranscriptOnlySwitch';

export default function Home() {
  // Local page state (not moved to contexts)
  const [isRecording, setIsRecordingState] = useState(false);
  const [barHeights, setBarHeights] = useState(['58%', '76%', '58%']);
  const [showRecoveryDialog, setShowRecoveryDialog] = useState(false);

  // Use contexts for state management
  const { meetingTitle, transcripts } = useTranscripts();
  const { transcriptModelConfig, selectedDevices } = useConfig();
  const recordingState = useRecordingState();

  // Extract status from global state
  const { status, isStopping, isProcessing, isSaving } = recordingState;

  // Hooks
  const { hasMicrophone, hasSystemAudio, checkPermissions, isChecking } = usePermissionCheck();
  const isLinux = useIsLinux();
  const { setIsMeetingActive, refetchMeetings, startNotesMeeting } = useSidebar();
  const { modals, messages, showModal, hideModal } = useModalState(transcriptModelConfig);
  const { isRecordingDisabled, setIsRecordingDisabled } = useRecordingStateSync(isRecording, setIsRecordingState, setIsMeetingActive);
  const { handleRecordingStart, requestAutoStart } = useRecordingStart(isRecording, setIsRecordingState, showModal);
  // Continue the most recent recording (2026-12-01): one tap to pick a ramble back up
  const [latest, setLatest] = useState<ContinueInfo | null>(null);
  useEffect(() => {
    if (recordingState.isRecording) return;
    invoke<ContinueInfo | null>('api_latest_recorded_meeting').then(setLatest).catch(() => setLatest(null));
  }, [recordingState.isRecording]);

  // Get handleRecordingStop function and setIsStopping (state comes from global context)
  const { handleRecordingStop, setIsStopping } = useRecordingStop(
    setIsRecordingState,
    setIsRecordingDisabled
  );

  // Recovery hook
  const {
    recoverableMeetings,
    isLoading: isLoadingRecovery,
    isRecovering,
    checkForRecoverableTranscripts,
    recoverMeeting,
    loadMeetingTranscripts,
    deleteRecoverableMeeting
  } = useTranscriptRecovery();

  const router = useRouter();

  // Startup recovery check
  useEffect(() => {
    const performStartupChecks = async () => {
      try {
        // Skip recovery check if currently recording or processing stop
        // This prevents the recovery dialog from showing when:
        if (recordingState.isRecording ||
          status === RecordingStatus.STOPPING ||
          status === RecordingStatus.PROCESSING_TRANSCRIPTS ||
          status === RecordingStatus.SAVING) {
          console.log('Skipping recovery check - recording in progress or processing');
          return;
        }

        // 1. Clean up old meetings (7+ days)
        try {
          await indexedDBService.deleteOldMeetings(7);
        } catch (error) {
          console.warn('⚠️ Failed to clean up old meetings:', error);
        }

        // 2. Clean up saved meetings (24+ hours after save)
        try {
          await indexedDBService.deleteSavedMeetings(24);
        } catch (error) {
          console.warn('⚠️ Failed to clean up saved meetings:', error);
        }

        // 3. Always check for recoverable meetings on startup
        // Don't skip based on sessionStorage - we need to check every time
        await checkForRecoverableTranscripts();
      } catch (error) {
        console.error('Failed to perform startup checks:', error);
      }
    };

    performStartupChecks();
  }, [checkForRecoverableTranscripts, recordingState.isRecording, status]);

  // Watch for recoverable meetings changes and show dialog once per session
  useEffect(() => {
    // Only show dialog if we have meetings and haven't shown it yet this session
    if (recoverableMeetings.length > 0) {
      const shownThisSession = sessionStorage.getItem('recovery_dialog_shown');
      if (!shownThisSession) {
        setShowRecoveryDialog(true);
        sessionStorage.setItem('recovery_dialog_shown', 'true');
      }
    }
  }, [recoverableMeetings]);

  // Handle recovery with toast notifications and navigation
  const handleRecovery = async (meetingId: string) => {
    const startedAt = currentPlace();
    try {
      const result = await recoverMeeting(meetingId);

      if (result.success) {
        toast.success('Meeting recovered successfully!', {
          description: result.audioRecoveryStatus?.status === 'success'
            ? 'Transcripts and audio recovered'
            : 'Transcripts recovered (no audio available)',
          action: result.meetingId ? {
            label: 'View Meeting',
            onClick: () => {
              router.push(`/meeting-details?id=${result.meetingId}`);
            }
          } : undefined,
          duration: 10000,
        });

        // Refresh sidebar to show the newly recovered meeting
        await refetchMeetings();

        // If no more recoverable meetings, clear session flag so dialog can show again
        if (recoverableMeetings.length === 0) {
          sessionStorage.removeItem('recovery_dialog_shown');
        }

        // Auto-navigate after a short delay
        if (result.meetingId) {
          setTimeout(() => {
            // Not if the person has moved on in the meantime
            if (stillThere(startedAt)) router.push(`/meeting-details?id=${result.meetingId}`);
          }, 2000);
        }
      }
    } catch (error) {
      toast.error('Failed to recover meeting', {
        description: error instanceof Error ? error.message : 'Unknown error occurred',
      });
      throw error;
    }
  };

  // Handle dialog close - clear session flag if no meetings left
  const handleDialogClose = () => {
    setShowRecoveryDialog(false);
    // If user closes dialog and there are no more meetings, clear the flag
    // This allows the dialog to show again next session if new meetings appear
    if (recoverableMeetings.length === 0) {
      sessionStorage.removeItem('recovery_dialog_shown');
    }
  };

  useEffect(() => {
    if (recordingState.isRecording) {
      const interval = setInterval(() => {
        setBarHeights(prev => {
          const newHeights = [...prev];
          newHeights[0] = Math.random() * 20 + 10 + 'px';
          newHeights[1] = Math.random() * 20 + 10 + 'px';
          newHeights[2] = Math.random() * 20 + 10 + 'px';
          return newHeights;
        });
      }, 300);

      return () => clearInterval(interval);
    }
  }, [recordingState.isRecording]);

  // Transcript and notes share one divider while recording, and the transcript can be hidden (PP1)
  const split = useSplitLayout('live', 0.6);
  const transcriptHidden = recordingState.isRecording && split.hidden;
  // Recording controls sit under the transcript, or under the notes when the transcript is hidden
  const liveLeft = recordingState.isRecording ? `${split.ratio * 100}%` : '100%';
  const liveRight = !recordingState.isRecording || transcriptHidden ? '0px' : `${(1 - split.ratio) * 100}%`;

  // Computed values using global status
  const isProcessingStop = status === RecordingStatus.PROCESSING_TRANSCRIPTS || isProcessing;
  // Nothing recording and nothing on screen: Home's paper scene
  const atRest = !recordingState.isRecording && transcripts.length === 0 &&
    ![RecordingStatus.STARTING, RecordingStatus.STOPPING, RecordingStatus.PROCESSING_TRANSCRIPTS, RecordingStatus.SAVING].includes(status);
  // React 18 has no inert prop, so it is set on the elements themselves
  const underHome = useRef<HTMLDivElement>(null);
  const controlsUnderHome = useRef<HTMLDivElement>(null);
  useEffect(() => {
    for (const el of [underHome.current, controlsUnderHome.current]) if (el) el.inert = atRest;
  });
  // Home's leaf starts a recording itself, so it says why when one will not start
  const startFromHome = async (thoughts = false) => {
    if (thoughts) requestThoughts();
    try {
      await handleRecordingStart();
    } catch (error) {
      const { title, message } = startError(error);
      showModal('errorAlert', `${title}. ${message}`);
    }
  };

  return (
    <div className="flex flex-col h-screen bg-surface">
      {/* All Modals supported*/}
      <SettingsModals
        modals={modals}
        messages={messages}
        onClose={hideModal}
      />

      {/* Recovery Dialog */}
      <TranscriptRecovery
        isOpen={showRecoveryDialog}
        onClose={handleDialogClose}
        recoverableMeetings={recoverableMeetings}
        onRecover={handleRecovery}
        onDelete={deleteRecoverableMeeting}
        onLoadPreview={loadMeetingTranscripts}
      />
      <div
        ref={split.containerRef}
        data-testid={recordingState.isRecording ? 'meeting-split' : undefined}
        className="relative flex flex-1 overflow-hidden"
        style={{ '--live-left': liveLeft, '--live-right': liveRight } as CSSProperties}
        {...(recordingState.isRecording ? split.containerProps : {})}
      >
        {transcriptHidden && <ShowTranscriptTab onShow={() => split.setHidden(false)} />}
        <HideTranscriptContext.Provider value={recordingState.isRecording ? () => split.setHidden(true) : null}>
          <div
            role="region"
            aria-label="Live transcript"
            // Under Home's paper scene at rest: out of reach of the keyboard and screen readers
            ref={underHome}
            aria-hidden={atRest || undefined}
            className={transcriptHidden ? 'hidden' : 'flex min-w-0 flex-shrink-0'}
            style={{ width: recordingState.isRecording ? `${split.ratio * 100}%` : '100%' }}
          >
            <TranscriptPanel
              isProcessingStop={isProcessingStop}
              isStopping={isStopping}
              showModal={showModal}
            />
          </div>
        </HideTranscriptContext.Provider>

        {/* Home at rest: the paper scene, with the leaf to record, as on the iPhone and iPad (PAD7) */}
        {atRest && (
          <PaperHome
            onRecord={() => void startFromHome()}
            onNewMeeting={() => void startNotesMeeting()}
            onThoughts={() => void startFromHome(true)}
            continueTitle={latest?.title}
            onContinue={latest ? () => {
              continueRecording(latest.id)
                .then(() => requestAutoStart())
                .catch((error) => toast.error('Could not continue the recording', { description: String(error) }));
            } : undefined}
            disabled={isRecordingDisabled || !hasMicrophone}
            top={
              <div className="relative mx-auto flex w-full max-w-xl flex-col items-center gap-3 px-6 pt-6">
                <LibraryOffer />
                {!isChecking && !isLinux && (
                  <PermissionWarning hasMicrophone={hasMicrophone} hasSystemAudio={hasSystemAudio} onRecheck={checkPermissions} isRechecking={isChecking} />
                )}
              </div>
            }
            bottom={<TranscriptOnlySwitch />}
          />
        )}
        {recordingState.isRecording && !transcriptHidden && (
          <RecordingHills
            className="pointer-events-none absolute bottom-0 left-0 z-0 h-44"
            style={{ width: 'var(--live-left)' }}
          />
        )}

        {/* My notes beside the live transcript (spec F-NOTE-1), with a divider between them (PP1) */}
        {recordingState.isRecording && !transcriptHidden && (
          <SplitSeparator ratio={split.ratio} className="flex" {...split.separatorProps} />
        )}
        {recordingState.isRecording && (
          <div className={`flex min-w-0 flex-1 ${transcriptHidden ? 'pb-36' : ''}`}>
            <LiveNotesPanel />
          </div>
        )}

        {/* Recording controls - only show when permissions are granted or already recording and not showing status messages */}
        {(hasMicrophone || isRecording) &&
          status !== RecordingStatus.PROCESSING_TRANSCRIPTS &&
          status !== RecordingStatus.SAVING && (
            <div
              ref={controlsUnderHome}
              aria-hidden={atRest || undefined}
              className={`absolute bottom-12 z-10 ${atRest ? 'invisible' : ''}`}
              style={{ left: recordingState.isRecording ? (transcriptHidden ? '2.25rem' : 0) : 0, right: 'var(--live-right)' }}
            >
              <div className="flex justify-center">
                <div className="w-2/3 min-w-[11rem] max-w-[750px] flex flex-col items-center gap-3">
                  <div className="bg-paper rounded-full flex items-center">
                    <RecordingControls
                      isRecording={recordingState.isRecording}
                      onRecordingStop={(callApi = true) => handleRecordingStop(callApi)}
                      onRecordingStart={handleRecordingStart}
                      onTranscriptReceived={() => { }} // Not actually used by RecordingControls
                      onStopInitiated={() => setIsStopping(true)}
                      barHeights={barHeights}
                      onTranscriptionError={(message) => {
                        showModal('errorAlert', message);
                      }}
                      isRecordingDisabled={isRecordingDisabled}
                      isParentProcessing={isProcessingStop}
                      selectedDevices={selectedDevices}
                      meetingName={meetingTitle}
                    />
                  </div>
                </div>
              </div>
            </div>
          )}

        {/* Status Overlays - Processing and Saving */}
        <StatusOverlays
          isProcessing={status === RecordingStatus.PROCESSING_TRANSCRIPTS && !recordingState.isRecording}
          isSaving={status === RecordingStatus.SAVING}
        />
      </div>
    </div>
  );
}
