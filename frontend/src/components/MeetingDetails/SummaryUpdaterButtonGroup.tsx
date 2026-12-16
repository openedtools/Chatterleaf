"use client";

import { Button } from '@/components/ui/button';
import { ButtonGroup } from '@/components/ui/button-group';
import { ClipboardPaste, Copy, Save, Loader2 } from 'lucide-react';
import { useRecordedOn } from '@/lib/recordedOn';

interface SummaryUpdaterButtonGroupProps {
  isSaving: boolean;
  isDirty: boolean;
  onSave: () => Promise<void>;
  onCopy: () => Promise<void>;
  /** Put a summary made elsewhere in its place (plan PW5) */
  onPaste: () => void;
}

export function SummaryUpdaterButtonGroup({
  isSaving,
  isDirty,
  onSave,
  onCopy,
  onPaste,
}: SummaryUpdaterButtonGroupProps) {
  const elsewhere = useRecordedOn() !== null;
  return (
    <ButtonGroup>
      {/* Save button */}
      {!elsewhere && <Button
        variant="outline"
        size="sm"
        className={`${isDirty ? 'bg-success-tint' : ""}`}
        title={isSaving ? "Saving" : "Save Changes"}
        onClick={() => {
          onSave();
        }}
        disabled={isSaving}
      >
        {isSaving ? (
          <>
            <Loader2 className="animate-spin" />
            <span className="hidden @[40rem]:inline">Saving...</span>
          </>
        ) : (
          <>
            <Save />
            <span className="hidden @[40rem]:inline">Save</span>
          </>
        )}
      </Button>}

      {/* Copy button */}
      <Button
        variant="outline"
        size="sm"
        title="Copy Summary"
        onClick={() => {
          onCopy();
        }}
        className="cursor-pointer"
      >
        <Copy />
        <span className="hidden @[40rem]:inline">Copy</span>
      </Button>

      {!elsewhere && <Button variant="outline" size="sm" title="Paste my own summary" aria-label="Paste my own summary" onClick={onPaste}>
        <ClipboardPaste />
        <span className="hidden @[48rem]:inline">Paste</span>
      </Button>}

    </ButtonGroup>
  );
}
