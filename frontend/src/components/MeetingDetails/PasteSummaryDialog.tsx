'use client';

import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Textarea } from '@/components/ui/textarea';

interface PasteSummaryDialogProps {
  /** There is a summary already, which this one takes the place of */
  replaces: boolean;
  /** Rejects when the summary could not be saved; the text then stays in the box */
  onSave: (text: string) => Promise<void>;
  onClose: () => void;
}

/** A box for a summary made elsewhere, such as another AI's answer (plan PW5). Mount it to show it. */
export function PasteSummaryDialog({ replaces, onSave, onClose }: PasteSummaryDialogProps) {
  const [text, setText] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      await onSave(text);
      onClose();
    } catch (e) {
      setError(String(e));
      setSaving(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => { if (!open && !saving) onClose(); }}>
      <DialogContent className="sm:max-w-[640px]">
        <DialogHeader>
          <DialogTitle>Paste my own summary</DialogTitle>
          <DialogDescription>
            Paste the answer from your AI, or write your own. Headings, lists and bold text are kept. Nothing is sent anywhere.
            {replaces && ' It takes the place of the summary that is here now.'}
          </DialogDescription>
        </DialogHeader>
        <Textarea
          autoFocus
          aria-label="Your summary"
          placeholder="Paste or write your summary here"
          value={text}
          onChange={(e) => setText(e.target.value)}
          className="h-[45vh] resize-none"
        />
        {error && <p role="alert" className="rounded-md bg-danger-tint px-3 py-2 text-sm text-danger">{error}</p>}
        <DialogFooter>
          <Button variant="outline" onClick={onClose} disabled={saving}>Cancel</Button>
          <Button onClick={() => void save()} disabled={saving || !text.trim()}>
            {saving ? 'Saving...' : replaces ? 'Replace summary' : 'Save summary'}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
