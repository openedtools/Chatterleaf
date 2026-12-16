"use client";

import { TranscriptEditProvider } from './TranscriptEditing';
import { Transcript, TranscriptSegmentData } from '@/types';
import { TranscriptView } from '@/components/TranscriptView';
import { VirtualizedTranscriptView } from '@/components/VirtualizedTranscriptView';
import { TranscriptButtonGroup } from './TranscriptButtonGroup';
import { HideTranscriptButton } from './useSplitLayout';
import { AudioStatus } from './AudioStatus';
import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { MeetingPart } from '@/lib/continueRecording';
import { useRecordedOn } from '@/lib/recordedOn';

interface TranscriptPanelProps {
  transcripts: Transcript[];
  customPrompt: string;
  onPromptChange: (value: string) => void;
  onCopyTranscript: () => void;
  onOpenMeetingFolder: () => Promise<void>;
  isRecording: boolean;
  disableAutoScroll?: boolean;

  // Optional pagination props (when using virtualization)
  usePagination?: boolean;
  segments?: TranscriptSegmentData[];
  hasMore?: boolean;
  isLoadingMore?: boolean;
  totalCount?: number;
  loadedCount?: number;
  onLoadMore?: () => void;

  // Retranscription props
  meetingId?: string;
  meetingFolderPath?: string | null;
  onRefetchTranscripts?: () => Promise<void>;
}

export function TranscriptPanel({
  transcripts,
  customPrompt,
  onPromptChange,
  onCopyTranscript,
  onOpenMeetingFolder,
  isRecording,
  disableAutoScroll = false,
  usePagination = false,
  segments,
  hasMore,
  isLoadingMore,
  totalCount,
  loadedCount,
  onLoadMore,
  meetingId,
  meetingFolderPath,
  onRefetchTranscripts,
}: TranscriptPanelProps) {
  const elsewhere = useRecordedOn() !== null;
  // Continued parts, for the dividers (2026-12-01); refreshed with the transcript
  const [parts, setParts] = useState<MeetingPart[]>([]);
  const lineCount = transcripts.length + (segments?.length ?? 0);
  useEffect(() => {
    if (!meetingId) return;
    let cancelled = false;
    invoke<MeetingPart[]>('api_meeting_parts', { meetingId })
      .then((found) => !cancelled && setParts(found ?? []))
      .catch(() => !cancelled && setParts([]));
    return () => {
      cancelled = true;
    };
  }, [meetingId, lineCount]);

  // Convert transcripts to segments if pagination is not used but we want virtualization
  const convertedSegments = useMemo(() => {
    if (usePagination && segments) {
      return segments;
    }
    // Convert transcripts to segments for virtualization
    return transcripts.map(t => ({
      id: t.id,
      timestamp: t.audio_start_time ?? 0,
      endTime: t.audio_end_time,
      text: t.text,
      confidence: t.confidence,
      speaker: t.speaker,
    }));
  }, [transcripts, usePagination, segments]);

  return (
    <div className="flex h-full min-w-0 w-full bg-paper flex-col relative @container">
      {/* Title area */}
      <div className="p-4 border-b border-line">
        <div className="flex items-center gap-2">
        <HideTranscriptButton />
        <div className="min-w-0 flex-1">
        <TranscriptButtonGroup
          continued={parts.length > 0}
          transcriptCount={usePagination ? (totalCount ?? convertedSegments.length) : (transcripts?.length || 0)}
          onCopyTranscript={onCopyTranscript}
          onOpenMeetingFolder={onOpenMeetingFolder}
          meetingId={meetingId}
          meetingFolderPath={meetingFolderPath}
          onRefetchTranscripts={onRefetchTranscripts}
        />
        </div>
        </div>
        {meetingId && meetingFolderPath && !elsewhere && <AudioStatus meetingId={meetingId} />}
      </div>

      {/* Transcript content - use virtualized view for better performance */}
      <div className="flex-1 overflow-hidden pb-4">
        <MaybeEditable meetingId={isRecording || elsewhere ? undefined : meetingId} onChanged={onRefetchTranscripts}>
        <VirtualizedTranscriptView
          segments={convertedSegments}
          parts={parts}
          isRecording={isRecording}
          isPaused={false}
          isProcessing={false}
          isStopping={false}
          enableStreaming={false}
          showConfidence={true}
          disableAutoScroll={disableAutoScroll}
          hasMore={hasMore}
          isLoadingMore={isLoadingMore}
          totalCount={totalCount}
          loadedCount={loadedCount}
          onLoadMore={onLoadMore}
        />
        </MaybeEditable>
      </div>

      {/* Custom prompt input at bottom of transcript section */}
      {!isRecording && !elsewhere && convertedSegments.length > 0 && (
        <div className="p-1 border-t border-line">
          <textarea
            placeholder="Add context for AI summary. For example people involved, meeting overview, objective etc..."
            className="w-full px-3 py-2 border border-line rounded-md text-sm focus:outline-none focus:ring-1 focus:ring-accent focus:border-accent bg-paper min-h-[80px] resize-y"
            value={customPrompt}
            onChange={(e) => onPromptChange(e.target.value)}
          />
        </div>
      )}
    </div>
  );
}

/** Lines can be edited in a saved meeting, never in the live transcript (plan PL5). */
function MaybeEditable({ meetingId, onChanged, children }: { meetingId?: string; onChanged?: () => Promise<void>; children: React.ReactNode }) {
  return meetingId ? <TranscriptEditProvider meetingId={meetingId} onChanged={onChanged}>{children}</TranscriptEditProvider> : <>{children}</>;
}
