'use client';

import { MoreAbout } from './MoreAbout';
import { CopyButton } from './CopyButton';
import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Plug, Unplug } from 'lucide-react';
import { toast } from 'sonner';
import { BRAND } from '@/lib/brand.generated';

interface ConnectorStatus {
  state: 'absent' | 'current' | 'stale' | 'partial' | 'unreadable';
  command: string;
  unreadable_file: string | null;
  claude_desktop_found: boolean;
}

const buttonClass =
  'flex items-center gap-2 min-h-9 px-4 rounded-control border text-sm transition-colors bg-surface border-line-strong text-ink hover:bg-surface-hover disabled:opacity-60';
const primaryClass =
  'flex items-center gap-2 min-h-9 px-4 rounded-control border text-sm transition-colors bg-accent-strong border-accent-strong text-on-accent hover:opacity-90 disabled:opacity-60';

/** The command other assistants (Claude Code and similar) run to start the connector. */
function addCommand(command: string): string {
  return `claude mcp add quire -- "${command}" --mcp`;
}

/** Connect to Claude (spec F-MCP-2): a read-only connector, added to Claude Desktop only on a click. */
export function ClaudeConnectorSettings() {
  const [status, setStatus] = useState<ConnectorStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [loadError, setLoadError] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setStatus(await invoke<ConnectorStatus>('api_claude_connector_status'));
      setLoadError(false);
    } catch (error) {
      console.error('Could not read the Claude connector status:', error);
      setLoadError(true);
    }
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const run = async (command: 'api_claude_connector_add' | 'api_claude_connector_remove') => {
    setBusy(true);
    try {
      const next = await invoke<ConnectorStatus>(command);
      setStatus(next);
      if (command === 'api_claude_connector_add') {
        toast.success(`${BRAND.name} was added to Claude Desktop`, { description: 'Quit and reopen Claude Desktop to use it.' });
      } else {
        toast.success(`${BRAND.name} was removed from Claude Desktop`, { description: 'Quit and reopen Claude Desktop to finish.' });
      }
    } catch (error) {
      toast.error('The change to Claude Desktop did not finish', { description: String(error) });
      await refresh();
    } finally {
      setBusy(false);
    }
  };

  const state = status?.state;

  return (
    <section aria-labelledby="claude-connector-title" className="bg-paper rounded-card border border-line p-6">
      <h3 id="claude-connector-title" className="text-lg font-semibold text-ink mb-1">Connect to Claude</h3>
      <p className="text-sm text-ink-muted">
        Let Claude read your meetings, so you can ask about them in a chat. Claude can search and read meetings, never change or delete them.
      </p>
      <MoreAbout>
        <p>
          Claude Desktop starts {BRAND.name} in a read-only mode when it needs your meetings. {BRAND.name} itself sends nothing anywhere. What Claude
          reads goes to Anthropic with the rest of that chat, under your Claude account&apos;s settings, so connect only if you are happy with that.
        </p>
        <p>It works whether or not {BRAND.name} is open. Remove it here at any time.</p>
      </MoreAbout>

      {loadError && (
        <p role="alert" className="mt-4 text-sm text-danger">
          The connector settings could not be read. Restart {BRAND.name} and try again.
        </p>
      )}

      {state === 'unreadable' && (
        <p role="alert" className="mt-4 text-sm text-danger">
          Claude Desktop&apos;s settings file could not be read, so {BRAND.name} will not change it. Fix or remove it, then come back.
          {status?.unreadable_file && <span className="block mt-1 text-xs font-mono break-all">{status.unreadable_file}</span>}
        </p>
      )}

      {status && (
        <div className="mt-4 space-y-4">
          {state !== 'unreadable' && (
          <div className="p-4 rounded-card border border-line bg-surface">
            <div className="text-sm text-ink mb-3" aria-live="polite">
              {state === 'current' && 'Connected to Claude Desktop. If Claude Desktop was open, quit and reopen it.'}
              {state === 'absent' && 'Not connected.'}
              {state === 'partial' &&
                `${BRAND.name} is in some of Claude Desktop's settings files on this computer, but not all. Claude may or may not be able to read your meetings. Add it to the rest, or remove it.`}
              {state === 'stale' && `Claude Desktop is set to start another copy of ${BRAND.name}. Update it to use this one.`}
            </div>
            {state === 'absent' && !status.claude_desktop_found && (
              <p className="text-sm text-ink-muted mb-3">Claude Desktop does not seem to be installed yet. Adding now prepares it for when it is.</p>
            )}
            <div className="flex flex-wrap gap-2">
              {state !== 'current' && (
                <button type="button" className={primaryClass} disabled={busy} onClick={() => run('api_claude_connector_add')}>
                  <Plug className="w-4 h-4" aria-hidden="true" />
                  {state === 'stale' ? 'Update in Claude Desktop' : `Add ${BRAND.name} to Claude Desktop`}
                </button>
              )}
              {state !== 'absent' && (
                <button type="button" className={buttonClass} disabled={busy} onClick={() => run('api_claude_connector_remove')}>
                  <Unplug className="w-4 h-4" aria-hidden="true" />
                  Remove from Claude Desktop
                </button>
              )}
            </div>
          </div>
          )}

          <div>
            <div className="flex items-center justify-between gap-2">
              <h4 className="text-sm font-medium text-ink">Other assistants</h4>
              <CopyButton text={addCommand(status.command)} what="connector command" />
            </div>
            <p className="text-sm text-ink-muted mb-2">For Claude Code, run this once in a terminal. Other assistants that take a command can use the same program and switch.</p>
            <code className="block text-xs font-mono text-ink-muted break-all p-3 rounded-control border border-line bg-surface">
              {addCommand(status.command)}
            </code>
          </div>
        </div>
      )}
    </section>
  );
}
