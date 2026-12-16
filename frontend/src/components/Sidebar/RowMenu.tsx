'use client';

import { useEffect, useState } from 'react';
import { ClipboardCopy, FileDown, Files, FolderSearch, Pencil, Trash2 } from 'lucide-react';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { copyForAI, exportEachFile, exportOneFile, savesMarkdownFiles, showFiles } from '@/lib/bundle';

export interface RowMenuTarget {
  kind: 'folder' | 'meeting';
  id: string;
  title: string;
  x: number;
  y: number;
}

interface RowMenuProps {
  target: RowMenuTarget | null;
  onClose: () => void;
  onRename: (target: RowMenuTarget) => void;
  onDelete: (target: RowMenuTarget) => void;
}

/** The right-click menu of a folder or a meeting, opened at the pointer or from the row's button. */
export function RowMenu({ target, onClose, onRename, onDelete }: RowMenuProps) {
  // The last target stays while the menu closes, so its items do not change under the pointer
  const [shown, setShown] = useState<RowMenuTarget | null>(null);
  const [hasFiles, setHasFiles] = useState(false);

  useEffect(() => {
    if (!target) return;
    setShown(target);
    if (target.kind !== 'folder') return;
    let gone = false;
    void savesMarkdownFiles().then((on) => { if (!gone) setHasFiles(on); });
    return () => { gone = true; };
  }, [target]);

  const row = target ?? shown;
  if (!row) return null;
  const folder = row.kind === 'folder';
  const bundle = folder ? { folderId: row.id } : { meetingId: row.id };
  const fileManager = navigator.userAgent.includes('Mac') ? 'Finder' : navigator.userAgent.includes('Windows') ? 'Explorer' : 'the file manager';

  return (
    <DropdownMenu open={!!target} onOpenChange={(open) => { if (!open) onClose(); }} modal={false}>
      <DropdownMenuTrigger asChild>
        <span aria-hidden="true" tabIndex={-1} className="pointer-events-none fixed h-0 w-0" style={{ left: row.x, top: row.y }} />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        key={`${row.id}-${row.x}-${row.y}`}
        align="start"
        sideOffset={2}
        className="w-60"
        aria-label={`Actions for ${row.title}`}
        onContextMenu={(e) => e.preventDefault()}
      >
        <DropdownMenuItem onSelect={() => void copyForAI(bundle)}>
          <ClipboardCopy aria-hidden="true" /> Copy everything for AI
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void exportOneFile(bundle)}>
          <FileDown aria-hidden="true" /> {folder ? 'Export as one file…' : 'Export as a file…'}
        </DropdownMenuItem>
        {folder && (
          <DropdownMenuItem onSelect={() => void exportEachFile(row.id)}>
            <Files aria-hidden="true" /> Export each meeting as a file…
          </DropdownMenuItem>
        )}
        {folder && hasFiles && (
          <DropdownMenuItem onSelect={() => void showFiles(row.id)}>
            <FolderSearch aria-hidden="true" /> Show in {fileManager}
          </DropdownMenuItem>
        )}
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={() => onRename(row)}>
          <Pencil aria-hidden="true" /> Rename
        </DropdownMenuItem>
        <DropdownMenuItem className="text-danger focus:text-danger" onSelect={() => onDelete(row)}>
          <Trash2 aria-hidden="true" /> Delete
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
