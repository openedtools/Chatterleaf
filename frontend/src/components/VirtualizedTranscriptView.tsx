'use client';

import { LineText } from './MeetingDetails/TranscriptEditing';
import { PaperNote } from './RecordingPaper';
import { NewMeetingButton } from '@/components/NewMeetingButton';
import { BRAND } from '@/lib/brand.generated';
import { Fragment, useCallback, useMemo, useRef, useReducer, startTransition, useEffect, useState, memo } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useAutoScroll } from "@/hooks/useAutoScroll";
import { useTranscriptStreaming } from "@/hooks/useTranscriptStreaming";
import { ConfidenceIndicator } from "./ConfidenceIndicator";
import { Tooltip, TooltipContent, TooltipTrigger } from "./ui/tooltip";
import { motion } from "framer-motion";
import { TranscriptSegmentData } from "@/types";
import { SpeakerChip } from "./Speakers/SpeakerChip";
import { onJumpToTime } from "@/lib/meetingEvents";
import { segmentAtTime } from "@/lib/ask";
import type { LivePreview } from '@/lib/livePreview';
import { continuedLabel, partAt, type MeetingPart } from '@/lib/continueRecording';
import { groupLines } from '@/lib/paragraphs';

/** "Continued at 14:05" above the first line of a continued part (2026-12-01). */
function ContinuedDivider({ part }: { part: MeetingPart | null }) {
    if (!part) return null;
    const label = continuedLabel(part.started_at);
    return (
        <div role="separator" aria-label={label} className="flex items-center gap-3 my-3 text-xs text-ink-muted" data-testid="continued-divider">
            <span className="h-px flex-1 bg-line" aria-hidden="true" />
            <span>{label}</span>
            <span className="h-px flex-1 bg-line" aria-hidden="true" />
        </div>
    );
}

export interface VirtualizedTranscriptViewProps {
    /** Transcript segments to display */
    segments: TranscriptSegmentData[];
    /** Whether recording is in progress */
    isRecording?: boolean;
    /** Whether recording is paused */
    isPaused?: boolean;
    /** Whether processing/finalizing transcription */
    isProcessing?: boolean;
    /** Whether stopping */
    isStopping?: boolean;
    /** Enable streaming effect for latest segment */
    enableStreaming?: boolean;
    /** Words as they are spoken (plan PP6), shown after the last line until the final text arrives */
    livePreview?: LivePreview | null;
    /** The speech model is still getting ready and its own note shows instead of "Listening for speech..." */
    modelLoading?: boolean;
    /** Continued parts of the meeting: a divider shows where each starts (2026-12-01) */
    parts?: MeetingPart[];
    /** Show confidence indicators */
    showConfidence?: boolean;
    /** Completely disable auto-scroll behavior (for meeting details page) */
    disableAutoScroll?: boolean;

    // Pagination props (infinite scroll)
    hasMore?: boolean;
    isLoadingMore?: boolean;
    totalCount?: number;
    loadedCount?: number;
    onLoadMore?: () => void;
}

// Threshold for enabling virtualization (below this, use simple rendering)
const VIRTUALIZATION_THRESHOLD = 10;

// Helper function to format seconds as recording-relative time [MM:SS]
function formatRecordingTime(seconds: number | undefined): string {
    if (seconds === undefined) return '[--:--]';

    const totalSeconds = Math.floor(seconds);
    const minutes = Math.floor(totalSeconds / 60);
    const secs = totalSeconds % 60;

    return `[${minutes.toString().padStart(2, '0')}:${secs.toString().padStart(2, '0')}]`;
}

// Helper function to remove filler words and repetitions
function cleanStopWords(text: string): string {
    const stopWords = ['uh', 'um', 'er', 'ah', 'hmm', 'hm', 'eh', 'oh'];

    let cleanedText = text;
    stopWords.forEach(word => {
        const pattern = new RegExp(`\\b${word}\\b[,\\s]*`, 'gi');
        cleanedText = cleanedText.replace(pattern, ' ');
    });

    return cleanedText.replace(/\s+/g, ' ').trim();
}

interface ParagraphLineData {
    id: string;
    timestamp: number;
    /** The words as shown (the typewriter's partial text while a line is streaming) */
    text: string;
    confidence?: number;
}

// Memoized transcript row: one paragraph, the lines of one speaker with short pauses between
// them (2026-12-01), under the first line's time. Each line is still its own line underneath:
// its own text to edit, its own time, its own jump target. During a live recording the newest
// three sit on small torn paper notes with the time above, and older ones are muted (PAD11).
const TranscriptParagraph = memo(function TranscriptParagraph({
    lines,
    isStreaming,
    showConfidence,
    speaker,
    showSpeakerName,
    jumpLineId,
    note,
    muted = false,
}: {
    lines: ParagraphLineData[];
    isStreaming: boolean;
    showConfidence: boolean;
    speaker?: string;
    showSpeakerName: boolean;
    jumpLineId?: string;
    /** On a paper note: the row's place, which sets its tilt */
    note?: number;
    /** An older line of a live recording */
    muted?: boolean;
}) {
    const first = lines[0];
    const several = lines.length > 1;
    const displayOf = (l: ParagraphLineData) => cleanStopWords(l.text) || (l.text.trim() === '' ? '[Silence]' : l.text);
    const onNote = note !== undefined;
    const ink = muted ? 'text-ink-muted' : 'text-ink';
    const time = (
        <Tooltip>
            <TooltipTrigger>
                <span className={`text-xs text-ink-muted flex-shrink-0 ${onNote ? 'tabular-nums' : 'mt-1 min-w-[50px]'}`}>
                    {formatRecordingTime(first.timestamp)}
                </span>
            </TooltipTrigger>
            <TooltipContent>
                {first.confidence !== undefined && showConfidence && (
                    <ConfidenceIndicator confidence={first.confidence} showIndicator={showConfidence} />
                )}
            </TooltipContent>
        </Tooltip>
    );

    const body = (
            <div className="flex items-start gap-2">
                {!onNote && time}
                <div className="flex-1">
                    {onNote && <div className="mb-0.5 flex">{time}</div>}
                    {speaker && showSpeakerName && (
                        <SpeakerChip transcriptId={first.id} alsoIds={lines.slice(1).map((l) => l.id)} speakerKey={speaker} showName />
                    )}
                    {isStreaming && onNote ? (
                        <p className="text-base text-ink leading-relaxed">{displayOf(first)}</p>
                    ) : isStreaming ? (
                        <div className="bg-surface border border-line rounded-lg px-3 py-2">
                            <p className="text-base text-ink leading-relaxed">{displayOf(first)}</p>
                        </div>
                    ) : (
                        <div className={`text-base ${ink} leading-relaxed`} data-testid="transcript-paragraph">
                            {lines.map((l, i) =>
                                several && l.text.trim() === '' ? null : (
                                    <Fragment key={l.id}>
                                        {i > 0 && ' '}
                                        <span id={`line-${l.id}`} className={`rounded-sm transition-colors ${jumpLineId === l.id ? 'bg-accent-tint' : ''}`}>
                                            <LineText inline lineId={l.id} text={l.text} shown={displayOf(l)} time={formatRecordingTime(l.timestamp)} />
                                        </span>
                                    </Fragment>
                                ),
                            )}
                        </div>
                    )}
                </div>
                {/* Hover-only control for lines that don't carry a visible speaker name */}
                {!(speaker && showSpeakerName) && (
                    <SpeakerChip transcriptId={first.id} alsoIds={lines.slice(1).map((l) => l.id)} speakerKey={speaker} showName={false} />
                )}
            </div>
    );

    return (
        <div id={`segment-${first.id}`} className="group mb-3 rounded-md">
            {onNote ? <PaperNote index={note}>{body}</PaperNote> : body}
        </div>
    );
});

export const VirtualizedTranscriptView: React.FC<VirtualizedTranscriptViewProps> = ({
    segments,
    isRecording = false,
    isPaused = false,
    isProcessing = false,
    isStopping = false,
    enableStreaming = false,
    livePreview = null,
    modelLoading = false,
    parts,
    showConfidence = true,
    disableAutoScroll = false,
    hasMore = false,
    isLoadingMore = false,
    totalCount = 0,
    loadedCount = 0,
    onLoadMore,
}) => {
    // Create scroll ref first - shared between virtualizer and auto-scroll hook
    const scrollRef = useRef<HTMLDivElement>(null);
    // Ref for infinite scroll trigger element
    const loadMoreTriggerRef = useRef<HTMLDivElement>(null);

    // Force re-render without flushSync (avoids React warning)
    const [, rerender] = useReducer((x: number) => x + 1, 0);

    // Streaming text effect hook (typewriter animation for new transcripts)
    const { streamingSegmentId, getDisplayText } = useTranscriptStreaming(
        segments,
        isRecording,
        enableStreaming
    );

    // Lines of one speaker with short pauses between them read as one paragraph (2026-12-01); a
    // line still being typed live stands alone, and a paragraph never crosses a continued part
    const breaks = useMemo(() => (parts ?? []).map((p) => p.offset_s), [parts]);
    const rows = useMemo(
        () =>
            groupLines(
                segments.map((seg) => ({ id: seg.id, start: seg.timestamp, end: seg.endTime, speaker: seg.speaker, text: seg.text, seg })),
                { breaks, isolate: (l) => l.id === streamingSegmentId },
            ),
        [segments, breaks, streamingSegmentId],
    );
    const rowIds = useMemo(() => rows.map((r) => ({ id: r.lines[0].id })), [rows]);

    // Setup virtualizer for efficient rendering of large lists
    const virtualizer = useVirtualizer({
        count: rows.length,
        getScrollElement: () => scrollRef.current,
        estimateSize: () => 60, // Estimated height per segment
        // Heights are remembered per paragraph, not per position: when a finished line joins the
        // paragraph above, every row below moves up one place, and index keys would hand each
        // its neighbour's height, so live lines drew over each other
        getItemKey: (index) => rows[index]?.lines[0].id ?? index,
        overscan: 10, // Render extra items above/below viewport
        onChange: () => {
            startTransition(() => {
                rerender();
            });
        },
    });

    // A clicked Ask citation scrolls to its line and marks it briefly (spec F-QA-4)
    const [jumpTarget, setJumpTarget] = useState<string | undefined>();
    useEffect(() => {
        let clear: ReturnType<typeof setTimeout> | undefined;
        const unsubscribe = onJumpToTime((seconds) => {
            const id = segmentAtTime(segments, seconds);
            if (!id) return;
            setJumpTarget(id);
            if (clear) clearTimeout(clear);
            clear = setTimeout(() => setJumpTarget(undefined), 2000);
        });
        return () => {
            unsubscribe();
            if (clear) clearTimeout(clear);
        };
    }, [segments]);

    // Custom hook for auto-scrolling (supports both virtualized and non-virtualized)
    // The paragraph holding the line a citation points at
    const jumpRowId = jumpTarget ? rows.find((r) => r.lines.some((l) => l.id === jumpTarget))?.lines[0].id : undefined;
    useAutoScroll({
        scrollRef,
        segments: rowIds,
        isRecording,
        isPaused,
        virtualizer,
        virtualizationThreshold: VIRTUALIZATION_THRESHOLD,
        disableAutoScroll,
        activeSegmentId: jumpRowId,
    });

    // Infinite scroll: IntersectionObserver to trigger loading more
    useEffect(() => {
        if (!onLoadMore || !hasMore || isLoadingMore || isRecording || segments.length === 0) {
            return;
        }

        const triggerElement = loadMoreTriggerRef.current;
        if (!triggerElement) return;

        const observer = new IntersectionObserver(
            (entries) => {
                if (entries[0].isIntersecting && hasMore && !isLoadingMore) {
                    onLoadMore();
                }
            },
            {
                root: null,
                rootMargin: '100px',
                threshold: 0,
            }
        );

        observer.observe(triggerElement);

        return () => observer.disconnect();
    }, [hasMore, isLoadingMore, onLoadMore, isRecording, segments.length]);

    // Scroll-based fallback for fast scrolling
    useEffect(() => {
        if (!onLoadMore || !hasMore || isLoadingMore || isRecording) return;

        const scrollElement = scrollRef.current;
        if (!scrollElement) return;

        let ticking = false;

        const handleScroll = () => {
            if (ticking || isLoadingMore || !hasMore) return;

            ticking = true;
            requestAnimationFrame(() => {
                const { scrollTop, scrollHeight, clientHeight } = scrollElement;
                const scrollBottom = scrollHeight - scrollTop - clientHeight;

                // Trigger load when within 200px of bottom
                if (scrollBottom < 200 && hasMore && !isLoadingMore) {
                    onLoadMore();
                }
                ticking = false;
            });
        };

        scrollElement.addEventListener('scroll', handleScroll, { passive: true });
        return () => scrollElement.removeEventListener('scroll', handleScroll);
    }, [onLoadMore, hasMore, isLoadingMore, isRecording]);

    // During a live recording the newest three paragraphs sit on paper notes (PAD11)
    const notesFrom = isRecording ? Math.max(0, rows.length - 3) : Infinity;

    // Use simple rendering for small lists, virtualization for large lists
    const useVirtualization = segments.length >= VIRTUALIZATION_THRESHOLD;

    return (
        <div ref={scrollRef} className="relative flex flex-col h-full overflow-y-auto px-4 py-2">
            {/* "Recording" or "Paused", the time and the line into the leaf sit above, in TranscriptPanel (PAD11) */}
            {/* Content - add padding when recording to prevent overlap */}
            <div className={isRecording ? 'pt-2' : ''}>
            {segments.length === 0 ? (
                // Empty state
                <motion.div
                    initial={{ opacity: 0 }}
                    animate={{ opacity: 1 }}
                    className="text-center text-ink-muted mt-8"
                >
                    {isRecording ? (
                        <>
                            {livePreview && !isPaused ? (
                                <div className="text-left"><LivePreviewLine preview={livePreview} /></div>
                            ) : modelLoading && !isPaused ? null : (
                            <>
                            <p className="text-sm text-ink-muted">
                                {isPaused ? 'Recording paused' : 'Listening for speech...'}
                            </p>
                            <p className="text-xs mt-1 text-ink-muted">
                                {isPaused ? 'Click resume to continue recording' : 'Speak to see live transcription'}
                            </p>
                            </>
                            )}
                        </>
                    ) : (
                        <>
                            <div className="relative pt-28">
                                <h1 className="font-serif text-3xl text-ink">Welcome to {BRAND.name}</h1>
                                <p className="text-sm mt-2 text-ink-muted">Start a meeting to take notes, or record to see live transcription.</p>
                                <NewMeetingButton className="mt-6" />
                            </div>
                        </>
                    )}
                </motion.div>
            ) : useVirtualization ? (
                // Virtualized rendering for large lists
                <>
                    <div
                        style={{
                            height: virtualizer.getTotalSize(),
                            width: "100%",
                            position: "relative",
                        }}
                    >
                        {virtualizer.getVirtualItems().map((virtualRow) => {
                            const row = rows[virtualRow.index];
                            const previousRow = virtualRow.index > 0 ? rows[virtualRow.index - 1] : null;

                            return (
                                <div
                                    key={row.lines[0].id}
                                    data-index={virtualRow.index}
                                    ref={virtualizer.measureElement}
                                    style={{
                                        position: "absolute",
                                        top: 0,
                                        left: 0,
                                        width: "100%",
                                        transform: `translateY(${virtualRow.start}px)`,
                                    }}
                                >
                                    <ContinuedDivider part={partAt(parts ?? [], row.start, previousRow ? previousRow.lines[previousRow.lines.length - 1].start : null)} />
                                    <TranscriptParagraph
                                        lines={row.lines.map((l) => ({ id: l.id, timestamp: l.start, text: getDisplayText(l.seg), confidence: l.seg.confidence }))}
                                        isStreaming={streamingSegmentId === row.lines[0].id}
                                        showConfidence={showConfidence}
                                        speaker={row.speaker ?? undefined}
                                        showSpeakerName={row.speaker !== rows[virtualRow.index - 1]?.speaker}
                                        jumpLineId={jumpTarget}
                                        note={virtualRow.index >= notesFrom ? virtualRow.index : undefined}
                                        muted={virtualRow.index < notesFrom && isRecording}
                                    />
                                </div>
                            );
                        })}
                    </div>

                    {/* Infinite scroll trigger and loading indicator */}
                    {(hasMore || isLoadingMore) && !isRecording && segments.length > 0 && (
                        <div ref={loadMoreTriggerRef} className="flex justify-center items-center py-4 mt-2">
                            {isLoadingMore ? (
                                <div className="flex items-center gap-2 text-ink-muted">
                                    <div className="w-4 h-4 border-2 border-line-strong border-t-ink rounded-full animate-spin" />
                                    <span className="text-sm">Loading more...</span>
                                </div>
                            ) : hasMore && totalCount > 0 ? (
                                <span className="text-sm text-ink-muted">
                                    Showing {loadedCount} of {totalCount} segments
                                </span>
                            ) : null}
                        </div>
                    )}

                    {/* Listening indicator when recording */}
                    {!isStopping && isRecording && !isPaused && !isProcessing && segments.length > 0 && (
                        livePreview ? <LivePreviewLine preview={livePreview} /> : (
                        <motion.div
                            initial={{ opacity: 0 }}
                            animate={{ opacity: 1 }}
                            exit={{ opacity: 0 }}
                            className="flex items-center gap-2 mt-4 text-ink-muted"
                        >
                            <div className="w-2 h-2 bg-accent-strong rounded-full animate-pulse"></div>
                            <span className="text-sm">Listening...</span>
                        </motion.div>
                        )
                    )}
                </>
            ) : (
                // Simple rendering for small lists (better animations)
                <>
                    <div className="space-y-1">
                        {rows.map((row, index) => {
                            const previousRow = index > 0 ? rows[index - 1] : null;

                            return (
                                <motion.div
                                    key={row.lines[0].id}
                                    initial={{ opacity: 0, y: 5 }}
                                    animate={{ opacity: 1, y: 0 }}
                                    transition={{ duration: 0.15 }}
                                >
                                    <ContinuedDivider part={partAt(parts ?? [], row.start, previousRow ? previousRow.lines[previousRow.lines.length - 1].start : null)} />
                                    <TranscriptParagraph
                                        lines={row.lines.map((l) => ({ id: l.id, timestamp: l.start, text: getDisplayText(l.seg), confidence: l.seg.confidence }))}
                                        isStreaming={streamingSegmentId === row.lines[0].id}
                                        showConfidence={showConfidence}
                                        speaker={row.speaker ?? undefined}
                                        showSpeakerName={row.speaker !== rows[index - 1]?.speaker}
                                        jumpLineId={jumpTarget}
                                        note={index >= notesFrom ? index : undefined}
                                        muted={index < notesFrom && isRecording}
                                    />
                                </motion.div>
                            );
                        })}
                    </div>

                    {/* Infinite scroll trigger (for small lists that grow) */}
                    {(hasMore || isLoadingMore) && !isRecording && segments.length > 0 && (
                        <div ref={loadMoreTriggerRef} className="flex justify-center items-center py-4 mt-2">
                            {isLoadingMore ? (
                                <div className="flex items-center gap-2 text-ink-muted">
                                    <div className="w-4 h-4 border-2 border-line-strong border-t-ink rounded-full animate-spin" />
                                    <span className="text-sm">Loading more...</span>
                                </div>
                            ) : hasMore && totalCount > 0 ? (
                                <span className="text-sm text-ink-muted">
                                    Showing {loadedCount} of {totalCount} segments
                                </span>
                            ) : null}
                        </div>
                    )}

                    {/* Listening indicator when recording */}
                    {!isStopping && isRecording && !isPaused && !isProcessing && segments.length > 0 && (
                        livePreview ? <LivePreviewLine preview={livePreview} /> : (
                        <motion.div
                            initial={{ opacity: 0 }}
                            animate={{ opacity: 1 }}
                            exit={{ opacity: 0 }}
                            className="flex items-center gap-2 mt-4 text-ink-muted"
                        >
                            <div className="w-2 h-2 bg-accent-strong rounded-full animate-pulse"></div>
                            <span className="text-sm">Listening...</span>
                        </motion.div>
                        )
                    )}
                </>
            )}
            </div>
        </div>
    );
};

/** The line being spoken (plan PP6): muted, and replaced by the final line when it closes. */
function LivePreviewLine({ preview }: { preview: LivePreview }) {
    const total = Math.max(0, Math.floor(preview.audio_start_time));
    const clock = `${Math.floor(total / 60).toString().padStart(2, '0')}:${(total % 60).toString().padStart(2, '0')}`;
    return (
        <div data-testid="live-preview" aria-live="off" className="mt-2 flex items-start gap-3 text-ink-muted">
            <span className="mt-0.5 shrink-0 font-mono text-xs">[{clock}]</span>
            <p className="text-sm italic leading-relaxed">
                {preview.text}
                <span className="ml-1 inline-block h-2 w-2 animate-pulse rounded-full bg-accent-strong align-middle" aria-hidden="true" />
            </p>
        </div>
    );
}
