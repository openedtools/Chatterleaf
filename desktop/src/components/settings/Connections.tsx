'use client';

// Connections: sync with the iPhone, iPad and other computers, the Markdown export for Obsidian,
// and the Claude connector. Each says plainly what it does before anything is written, and
// every action that removes files asks a second time.

import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import {
  chooseFolder,
  connectorAdd,
  connectorRemove,
  connectorStatus,
  connectorTest,
  markdownExportAll,
  markdownReplace,
  markdownStatus,
  markdownTurnOff,
  markdownTurnOn,
  onSynced,
  folderName,
  isAppFolder,
  syncLine,
  syncNow,
  syncAnyway,
  syncPreview,
  syncRemoveFiles,
  syncStatus,
  syncTurnOff,
  syncTurnOn,
  type ConnectorStatus,
  type ConnectorTest,
  type MarkdownStatus,
  type SyncPreview,
  type SyncStatus,
} from '@/lib/connections';
import { Problem, Setting, Switch } from './parts';

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const said = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** An inline question takes the keyboard's focus when it opens, on its first button */
function useFocusOnOpen(open: boolean): RefObject<HTMLDivElement | null> {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (open) ref.current?.querySelector<HTMLElement>('button')?.focus();
  }, [open]);
  return ref;
}

/** Runs an action with a busy flag and a plain problem line */
function useAction() {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const run = useCallback(async <T,>(act: () => Promise<T>): Promise<T | undefined> => {
    setBusy(true);
    setProblem(null);
    try {
      return await act();
    } catch (e) {
      setProblem(said(e));
      return undefined;
    } finally {
      setBusy(false);
    }
  }, []);
  return { busy, problem, run, setProblem };
}

function SyncSettings() {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [asked, setAsked] = useState<{ folder: string; preview: SyncPreview } | null>(null);
  const [removing, setRemoving] = useState(false);
  const [removed, setRemoved] = useState<string | null>(null);
  const { busy, problem, run, setProblem } = useAction();
  const syncAsk = useFocusOnOpen(!!asked);

  const read = useCallback(() => {
    syncStatus().then(setStatus, (e) => setProblem(said(e)));
  }, [setProblem]);
  useEffect(() => {
    read();
    const off = onSynced(read);
    const every = window.setInterval(read, 30_000);
    return () => {
      window.clearInterval(every);
      void off.then((f) => f());
    };
  }, [read]);

  const pick = async (folder: string | null) => {
    if (!folder) return;
    const preview = await run(() => syncPreview(folder));
    if (preview) setAsked({ folder, preview });
  };
  const choose = async () => {
    const folder = await run(() => chooseFolder('Choose a folder for the shared library'));
    await pick(folder ?? null);
  };

  return (
    <>
      <Setting
        id="sync"
        label="Sync with my other devices"
        hint="Your meetings, folders and people, shared through a folder iCloud Drive keeps in step with the iPhone, the iPad and other computers. Audio, keys and settings never go there."
      >
        <Switch
          on={!!status?.enabled}
          disabled={busy || !status}
          labelledBy="sync-label"
          onChange={(on) => {
            if (on) void (status?.folder ? pick(status.folder) : status?.suggested_folder ? pick(status.suggested_folder) : choose());
            else void run(syncTurnOff).then((s) => s && setStatus(s));
          }}
        />
        <span className="value" role="status" data-testid="sync-line">
          {status ? syncLine(status) : ''}
        </span>
        {removed && (
          <span className="value" role="status">
            {removed}
          </span>
        )}
      </Setting>

      {asked && (
        <div className="connection-confirm" role="dialog" aria-label="Turn sync on" data-testid="sync-confirm" ref={syncAsk}>
          <p className="connection-folder" title={asked.folder}>
            {folderName(asked.folder)}
          </p>
          {asked.preview.found ? (
            <p>
              A Chatterleaf library is already here. Joining it adds {plural(asked.preview.to_add, 'meeting')} from your other devices, shares{' '}
              {plural(asked.preview.to_share, 'meeting')} from this computer
              {asked.preview.to_combine > 0 ? `, and makes ${plural(asked.preview.to_combine, 'folder')} with the same name into one` : ''}. A safety copy of your
              meetings is made first.
            </p>
          ) : asked.preview.downloading ? (
            <p>A library is here, but iCloud has not finished downloading it. Wait a moment, then choose this folder again.</p>
          ) : (
            <p>
              This folder is not a Chatterleaf library yet. Start a new library here, with {plural(asked.preview.to_share, 'meeting')} from this computer? If
              your other devices already sync, choose the folder they use instead. On an iPhone or iPad, turn on Sync with iCloud first, and a Mac finds it by itself.
            </p>
          )}
          <p className="setting-hint">
            Everything in this folder is copied to Apple&rsquo;s iCloud when it is in iCloud Drive: transcripts, summaries, notes and names. Apple keeps it encrypted,
            and fully end to end with Advanced Data Protection on.
          </p>
          {asked.preview.leaves_current && (
            <p className="setting-hint">
              Meetings you deleted on this computer are deleted there too. The folder used now stays as it is, and devices that use it keep following it until you change them too.
            </p>
          )}
          {isAppFolder(asked.folder) && <p className="setting-hint">API keys do not come along to a computer: paste each one here once, where you choose the service.</p>}
          <div className="connection-buttons">
            {!asked.preview.downloading && (
              <button
                type="button"
                className="settings-button"
                disabled={busy}
                onClick={() =>
                  void run(() => syncTurnOn(asked.folder, !asked.preview.found)).then((s) => {
                    if (s) {
                      setStatus(s);
                      setAsked(null);
                    }
                  })
                }
              >
                {asked.preview.found ? 'Join this library' : 'Start a new library here'}
              </button>
            )}
            <button type="button" className="quiet-button" onClick={() => void choose()} disabled={busy}>
              Another folder&hellip;
            </button>
            <button type="button" className="quiet-button" onClick={() => setAsked(null)}>
              Cancel
            </button>
          </div>
        </div>
      )}

      {status?.folder && !asked && (
        <Setting id="sync-folder" label="Shared folder" hint={status.long_path ? 'This path is long: Windows may refuse some files in it. A shorter folder is safer.' : 'Changing it means your other devices stop following until you choose the new folder on them too.'}>
          <span className="path" title={status.folder}>
            {folderName(status.folder)}
          </span>
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void choose()}>
            Change folder&hellip;
          </button>
          {status.enabled && (
            <button type="button" className="quiet-button" disabled={busy} onClick={() => void run(syncNow).then((s) => s && setStatus(s))}>
              Sync now
            </button>
          )}
          {status.enabled && status.may_sync_anyway && (
            <button type="button" className="quiet-button" disabled={busy} onClick={() => void run(syncAnyway).then((s) => s && setStatus(s))}>
              Sync anyway
            </button>
          )}
        </Setting>
      )}

      {status?.icloud_folder && !asked && (
        <Setting id="sync-icloud" label="Your iPhone or iPad uses iCloud" hint="It keeps its library in Chatterleaf's own folder in iCloud Drive. Until this Mac uses that folder too, new meetings do not go between them.">
          <button type="button" className="settings-button" disabled={busy} onClick={() => void pick(status.icloud_folder)}>
            Use it on this Mac&hellip;
          </button>
        </Setting>
      )}

      {status?.enabled && status.devices.length > 0 && (
        <Setting id="sync-devices" label="Also in this library" hint="Their meetings show here read-only: change them on the device that recorded them.">
          <span className="value">{status.devices.join(', ')}</span>
        </Setting>
      )}

      {status?.folder && (
        <Setting id="sync-remove" label="Remove this computer's files" hint="Takes this computer's meetings out of the shared folder and turns sync off. Your meetings here stay; files changed elsewhere stay too.">
          {removing ? (
            <>
              <button
                type="button"
                className="settings-button"
                disabled={busy}
                onClick={() =>
                  void run(syncRemoveFiles).then((r) => {
                    setRemoving(false);
                    if (r) setRemoved(`${plural(r.removed, 'file')} removed${r.kept ? `, ${plural(r.kept, 'changed file')} left in place` : ''}.`);
                    read();
                  })
                }
              >
                Yes, remove them
              </button>
              <button type="button" className="quiet-button" onClick={() => setRemoving(false)}>
                Keep them
              </button>
            </>
          ) : (
            <button type="button" className="quiet-button" disabled={busy} onClick={() => setRemoving(true)}>
              Remove&hellip;
            </button>
          )}
        </Setting>
      )}
      <Problem text={problem} />
    </>
  );
}

function MarkdownSettings() {
  const [status, setStatus] = useState<MarkdownStatus | null>(null);
  const [asked, setAsked] = useState<string | null>(null);
  const [replacing, setReplacing] = useState<string | null>(null);
  const [report, setReport] = useState<string | null>(null);
  const { busy, problem, run, setProblem } = useAction();
  const markdownAsk = useFocusOnOpen(!!asked);
  const changedList = useRef<HTMLUListElement>(null);
  const read = useCallback(() => {
    markdownStatus().then(setStatus, (e) => setProblem(said(e)));
  }, [setProblem]);
  useEffect(read, [read]);

  const choose = async () => {
    const folder = await run(() => chooseFolder('Choose a folder for Markdown files'));
    if (folder) setAsked(folder);
  };
  const done = (r: { written: number; changed_outside: number; failed: number } | undefined) => {
    if (r) setReport(`${plural(r.written, 'file')} written${r.changed_outside ? `, ${plural(r.changed_outside, 'changed file')} left alone` : ''}${r.failed ? `, ${r.failed} could not be written` : ''}.`);
    read();
  };

  return (
    <>
      <Setting id="markdown-export" label="Copy meetings as Markdown" hint="One file per meeting, for Obsidian or any notes app: your notes, the summary and the transcript. Files you change there are never overwritten.">
        <Switch
          on={!!status?.enabled}
          disabled={busy || !status}
          labelledBy="markdown-export-label"
          onChange={(on) => {
            if (on) void (status?.folder ? Promise.resolve(setAsked(status.folder)) : choose());
            else void run(markdownTurnOff).then((s) => s && setStatus(s));
          }}
        />
        {status?.enabled && (
          <span className="value" role="status">
            {report ?? `${plural(status.exported, 'meeting')} in the folder.`}
          </span>
        )}
      </Setting>
      {asked && (
        <div className="connection-confirm" role="dialog" aria-label="Turn the Markdown export on" data-testid="markdown-confirm" ref={markdownAsk}>
          <p className="connection-folder">{asked}</p>
          <p>Every meeting is written here as a Markdown file, and kept up to date as you change it. Nothing else in the folder is touched.</p>
          <div className="connection-buttons">
            <button
              type="button"
              className="settings-button"
              disabled={busy}
              onClick={() =>
                void run(() => markdownTurnOn(asked)).then((r) => {
                  if (r) setAsked(null);
                  done(r);
                })
              }
            >
              Write the files
            </button>
            <button type="button" className="quiet-button" onClick={() => void choose()} disabled={busy}>
              Another folder&hellip;
            </button>
            <button type="button" className="quiet-button" onClick={() => setAsked(null)}>
              Cancel
            </button>
          </div>
        </div>
      )}
      {status?.folder && !asked && (
        <Setting id="markdown-folder" label="Markdown folder" hint="Separate from the shared sync folder, so the two never mix.">
          <span className="path" title={status.folder}>
            {status.folder}
          </span>
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void choose()}>
            Change folder&hellip;
          </button>
          {status.enabled && (
            <button type="button" className="quiet-button" disabled={busy} onClick={() => void run(markdownExportAll).then(done)}>
              Export all now
            </button>
          )}
        </Setting>
      )}
      {status?.enabled && status.changed.length > 0 && (
        <Setting id="markdown-changed" label="Changed in another app" hint="These files were edited or moved outside Chatterleaf, so they are left as they are. Replace one to write Chatterleaf's version over it." wide>
          <ul className="connection-list" ref={changedList}>
            {status.changed.map((c, i) => (
              <li key={c.meeting_id}>
                <span>
                  {c.title} <span className="setting-hint">({c.state === 'missing' ? 'moved or deleted' : 'edited'})</span>
                </span>
                {replacing === c.meeting_id ? (
                  <button
                    type="button"
                    className="settings-button"
                    disabled={busy}
                    autoFocus
                    onClick={() =>
                      void run(() => markdownReplace(c.meeting_id)).then((s) => {
                        setReplacing(null);
                        if (!s) return;
                        setStatus(s);
                        // The keyboard stays in the list: on the row that takes this one's place, or
                        // on the export's switch once the list is empty
                        window.setTimeout(() => {
                          const rows = changedList.current?.querySelectorAll<HTMLElement>('button');
                          const next = rows?.[Math.min(i, rows.length - 1)] ?? document.querySelector<HTMLElement>('#setting-markdown-export [role="switch"]');
                          next?.focus();
                        }, 0);
                      })
                    }
                  >
                    Replace it
                  </button>
                ) : (
                  <button type="button" className="quiet-button" onClick={() => setReplacing(c.meeting_id)} aria-label={`Replace ${c.title}`}>
                    Replace&hellip;
                  </button>
                )}
              </li>
            ))}
          </ul>
        </Setting>
      )}
      <Problem text={problem} />
    </>
  );
}

const STATES: Record<ConnectorStatus['state'], string> = {
  absent: 'Not added to Claude Desktop yet.',
  current: 'Added. Restart Claude Desktop if it was open, then ask it about your meetings.',
  stale: 'Claude Desktop starts another copy of Chatterleaf. Add it again to use this one.',
  partial: 'Added to some of Claude Desktop\u2019s settings, not all. Add it again to finish.',
  unreadable: 'Claude Desktop\u2019s settings file could not be read, so it was left as it is.',
};

function ClaudeSettings() {
  const [status, setStatus] = useState<ConnectorStatus | null>(null);
  const [tested, setTested] = useState<ConnectorTest | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  const { busy, problem, run, setProblem } = useAction();
  useEffect(() => {
    connectorStatus().then(setStatus, (e) => setProblem(said(e)));
  }, [setProblem]);
  const on = status?.state === 'current';
  const copy = async (what: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(what);
    } catch {
      setProblem('Copying did not work here. Select the text and copy it instead.');
    }
  };
  return (
    <>
      <Setting
        id="claude-connector"
        label="Let Claude read my meetings"
        hint="Claude Desktop can search and read your meetings, never change them. Its answers come from Anthropic's servers, so what it reads goes there."
      >
        <Switch
          on={on}
          disabled={busy || !status || status.state === 'unreadable'}
          labelledBy="claude-connector-label"
          onChange={(want) => void run(want ? connectorAdd : connectorRemove).then((s) => s && (setStatus(s), setTested(null)))}
        />
        {status && (
          <span className="value" role="status" data-testid="connector-line">
            {STATES[status.state]}
            {!status.claude_desktop_found && status.state === 'absent' ? ' Claude Desktop does not seem to be installed on this computer.' : ''}
            {status.development ? ' (A development build: this writes a stand-in settings file, not Claude Desktop\u2019s.)' : ''}
          </span>
        )}
      </Setting>
      {status?.unreadable_file && (
        <Setting id="claude-unreadable" label="Settings file to fix" hint="Fix or remove it in Claude Desktop, then try again.">
          <span className="path">{status.unreadable_file}</span>
        </Setting>
      )}
      {status && (
        <Setting id="claude-test" label="Test the connection" hint="Starts the connector the way Claude Desktop does and asks it for your folders.">
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void run(connectorTest).then((t) => t && setTested(t))}>
            Test
          </button>
          {tested && (
            <span className="value" role="status" data-testid="connector-test">
              {tested.ok && tested.meetings !== null ? `${tested.message} (${plural(tested.meetings, 'meeting')})` : tested.message}
            </span>
          )}
        </Setting>
      )}
      {status && (
        <Setting
          id="claude-config"
          label="Add it by hand"
          wide
          hint="For Claude Desktop's settings file, or any assistant that takes a command: it runs Chatterleaf with --mcp and reads your meetings."
        >
          <pre className="connection-config" tabIndex={0} aria-label="Claude Desktop settings">
            {status.config}
          </pre>
          <div className="connection-buttons">
            <button type="button" className="quiet-button" onClick={() => void copy('config', status.config)}>
              {copied === 'config' ? 'Copied' : 'Copy settings'}
            </button>
            <button type="button" className="quiet-button" onClick={() => void copy('command', `"${status.command}" --mcp`)}>
              {copied === 'command' ? 'Copied' : 'Copy command'}
            </button>
          </div>
        </Setting>
      )}
      <Problem text={problem} />
    </>
  );
}

export function ConnectionsSection() {
  return (
    <>
      <h3 className="connection-heading">Your other devices</h3>
      <SyncSettings />
      <h3 className="connection-heading">Obsidian and other notes apps</h3>
      <MarkdownSettings />
      <h3 className="connection-heading">Claude</h3>
      <ClaudeSettings />
    </>
  );
}
