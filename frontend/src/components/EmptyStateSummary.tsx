'use client';

import { PaperScrap } from '@/components/HomePaper';
import { motion } from 'framer-motion';
import { ClipboardPaste, Sparkles } from 'lucide-react';
import { Button } from '@/components/ui/button';
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from '@/components/ui/tooltip';

interface EmptyStateSummaryProps {
  onGenerate: () => void;
  /** Add a summary made elsewhere (plan PW5) */
  onPaste: () => void;
  hasModel: boolean;
  isGenerating?: boolean;
  error?: string | null;
}

export function EmptyStateSummary({
  onGenerate,
  onPaste,
  hasModel,
  isGenerating = false,
  error = null,
}: EmptyStateSummaryProps) {
  return (
    <motion.div
      initial={{ opacity: 0, scale: 0.95 }}
      animate={{ opacity: 1, scale: 1 }}
      transition={{ duration: 0.3, ease: 'easeOut' }}
      className="flex flex-col items-center justify-center h-full p-8 text-center"
    >
      <PaperScrap width={180} className="mb-4" />
      <h3 className="text-lg font-semibold text-ink mb-2">
        No summary yet
      </h3>
      <p className="text-sm text-ink-muted mb-6 max-w-md">
        Have the key points, action items and decisions written here. Or use your own AI: click Copy notes + transcript
        above, give it to your AI, then paste its answer.
      </p>

      {error && (
        <p role="alert" className="mb-4 max-w-md rounded-md bg-danger-tint px-3 py-2 text-sm text-danger">
          {error}
        </p>
      )}

      <TooltipProvider>
        <Tooltip>
          <TooltipTrigger asChild>
            <div>
              <Button
                onClick={onGenerate}
                disabled={!hasModel || isGenerating}
                className="gap-2"
              >
                <Sparkles className="w-4 h-4" />
                {isGenerating ? 'Generating...' : error ? 'Retry summary' : 'Generate Summary'}
              </Button>
            </div>
          </TooltipTrigger>
          {!hasModel && (
            <TooltipContent>
              <p>Please select a model in Settings first</p>
            </TooltipContent>
          )}
        </Tooltip>
      </TooltipProvider>

      <Button variant="outline" onClick={onPaste} disabled={isGenerating} className="mt-3 gap-2">
        <ClipboardPaste className="w-4 h-4" />
        Paste my own summary
      </Button>

      {!hasModel && (
        <p className="text-xs text-warning mt-3">
          Please select a model in Settings first
        </p>
      )}
    </motion.div>
  );
}
