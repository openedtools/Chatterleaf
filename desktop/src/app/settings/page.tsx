'use client';

// Settings, as the owner chose (concept C, 2026-12-19): a quiet list of sections on the left and
// the open section on the right as one sheet of paper, each setting with a grey line saying what
// it does. A search at the top finds a setting and opens it; Privacy starts with one sentence
// saying what leaves the computer. A section opens by link: /settings/?section=privacy.

import { Suspense, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { isFindKey } from '@/lib/keys';
import { aiSettings, inApp, onRetention, preferences, retentionView, setAutoName, setReminder, speechService } from '@/lib/api';
import { SECTIONS, searchSettings, sectionsWith, SETTINGS, type SectionId } from '@/lib/settings';
import type { AiView, Preferences, RetentionView, SpeechServiceView } from '@/lib/types';
import { GearIcon, InfoIcon, LinesIcon, LinkIcon, ListIcon, LockIcon, FolderIcon, MicIcon, SearchIcon } from '@/components/Icons';
import { Problem, Sheet } from '@/components/settings/parts';
import { PrivacySection, PrivacySentence } from '@/components/settings/Privacy';
import { SummariesSection } from '@/components/settings/Summaries';
import { AboutSection, LibrarySection, RecordingSection, TranscriptionSection } from '@/components/settings/Sections';
import { ConnectionsSection } from '@/components/settings/Connections';
import { GeneralSection } from '@/components/settings/General';

const ICONS: Record<SectionId, () => ReactNode> = {
  recording: MicIcon,
  transcription: LinesIcon,
  summaries: ListIcon,
  library: FolderIcon,
  privacy: LockIcon,
  connections: LinkIcon,
  general: GearIcon,
  about: InfoIcon,
};

function isSection(s: string | null): s is SectionId {
  return SECTIONS.some((x) => x.id === s);
}

function SettingsPage() {
  const params = useSearchParams();
  const router = useRouter();
  const path = usePathname();
  const asked = params.get('section');
  const section: SectionId = isSection(asked) ? asked : 'recording';
  const [query, setQuery] = useState('');
  const [flash, setFlash] = useState<string | null>(null);
  const [ai, setAi] = useState<AiView | null>(null);
  const [retention, setRetentionView] = useState<RetentionView | null>(null);
  const [prefs, setPrefs] = useState<Preferences | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  /** The summary or recordings settings could not be read, so the privacy sentence says so */
  const [unread, setUnread] = useState(false);
  const search = useRef<HTMLInputElement>(null);

  const load = useCallback(async () => {
    if (!inApp()) {
      setProblem('Settings can be changed only inside the Chatterleaf app.');
      return;
    }
    const [a, r, p] = await Promise.allSettled([aiSettings(), retentionView(), preferences()]);
    if (a.status === 'fulfilled') setAi(a.value);
    if (r.status === 'fulfilled') setRetentionView(r.value);
    if (p.status === 'fulfilled') setPrefs(p.value);
    setUnread(a.status === 'rejected' || r.status === 'rejected');
    const failed = [a, r, p].find((x) => x.status === 'rejected') as PromiseRejectedResult | undefined;
    if (failed) setProblem(String(failed.reason));
  }, []);

  useEffect(() => {
    void load();
    let stop: (() => void) | null = null;
    let live = true;
    if (inApp())
      onRetention(() => void retentionView().then(setRetentionView).catch(() => {})).then((u) => {
        if (live) stop = u;
        else u();
      });
    return () => {
      live = false;
      stop?.();
    };
  }, [load]);

  // Parity: whether live recordings go to Soniox, for the sentence under Privacy
  const [service, setService] = useState<SpeechServiceView | null>(null);
  useEffect(() => {
    if (inApp()) speechService().then(setService, () => setUnread(true));
  }, []);

  const open = useCallback((id: SectionId) => router.replace(`${path}?section=${id}`, { scroll: false }), [router, path]);

  /** Opens the setting's section and brings the setting into view, lit for a moment */
  const goTo = useCallback(
    (setting: string) => {
      const info = SETTINGS.find((s) => s.id === setting);
      if (!info) return;
      setQuery('');
      open(info.section);
      setFlash(setting);
    },
    [open],
  );

  useEffect(() => {
    if (!flash) return;
    let tries = 0;
    const find = () => {
      const el = document.getElementById(`setting-${flash}`);
      if (!el) {
        if (tries++ < 20) timer = window.setTimeout(find, 50);
        return;
      }
      el.scrollIntoView({ block: 'center', behavior: 'auto' });
      el.classList.add('lit');
      (el.querySelector('input, select, button, [role="switch"]') as HTMLElement | null)?.focus({ preventScroll: true });
      timer = window.setTimeout(() => {
        el.classList.remove('lit');
        setFlash(null);
      }, 1600);
    };
    let timer = window.setTimeout(find, 0);
    return () => window.clearTimeout(timer);
  }, [flash, section]);

  // Command and F (Control and F off the Mac) finds a setting
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (isFindKey(e)) {
        e.preventDefault();
        search.current?.focus();
        search.current?.select();
      }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, []);

  const matches = useMemo(() => searchSettings(query), [query]);
  const withMatches = useMemo(() => sectionsWith(matches), [matches]);
  const searching = query.trim().length > 0;
  const info = SECTIONS.find((s) => s.id === section)!;

  const actAi = useCallback(async (work: () => Promise<AiView>) => {
    setProblem(null);
    try {
      setAi(await work());
    } catch (e) {
      setProblem(String(e));
    }
  }, []);

  const savePref = async (change: Partial<Preferences>, work: () => Promise<void>) => {
    const before = prefs;
    setPrefs((p) => (p ? { ...p, ...change } : p));
    try {
      await work();
    } catch (e) {
      setPrefs(before);
      setProblem(String(e));
    }
  };

  return (
    <div className="settings" data-testid="settings">
      <header className="settings-head">
        <h1>Settings</h1>
        <div className="settings-search">
          <SearchIcon />
          <input
            ref={search}
            type="search"
            placeholder="Search settings"
            aria-label="Search settings"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && matches[0]) goTo(matches[0].id);
              if (e.key === 'Escape') setQuery('');
            }}
          />
        </div>
      </header>
      <div className="settings-body">
        <nav className="settings-nav" aria-label="Settings sections">
          {SECTIONS.map((s) => {
            const Icon = ICONS[s.id];
            return (
              <button
                key={s.id}
                type="button"
                className="settings-nav-row"
                aria-current={!searching && s.id === section ? 'page' : undefined}
                data-dim={searching && !withMatches.has(s.id) ? true : undefined}
                onClick={() => {
                  setQuery('');
                  open(s.id);
                }}
              >
                <Icon />
                {s.title}
              </button>
            );
          })}
        </nav>
        {searching ? (
          <Sheet label="Search results">
            <h2>Settings matching &ldquo;{query.trim()}&rdquo;</h2>
            {matches.length === 0 ? (
              <p className="settings-lede">Nothing matches. Try another word, such as &ldquo;microphone&rdquo;, &ldquo;delete&rdquo; or &ldquo;key&rdquo;.</p>
            ) : (
              <ul className="settings-results">
                {matches.map((m) => (
                  <li key={m.id}>
                    <button type="button" onClick={() => goTo(m.id)}>
                      <span className="result-name">{m.label}</span>
                      <span className="result-where">{SECTIONS.find((s) => s.id === m.section)?.title}</span>
                      <span className="result-hint">{m.hint}</span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Sheet>
        ) : (
          <Sheet label={info.title}>
            {section === 'privacy' && <PrivacySentence service={service} ai={ai} retention={retention} unread={unread} goTo={goTo} />}
            <h2>{info.title}</h2>
            <p className="settings-lede">{info.lede}</p>
            <Problem text={problem} />
            {section === 'recording' && <RecordingSection />}
            {section === 'transcription' && <TranscriptionSection allowCloud={ai?.allow_cloud ?? false} goTo={goTo} onService={setService} />}
            {section === 'summaries' &&
              (ai ? (
                <SummariesSection
                  view={ai}
                  act={actAi}
                  autoName={prefs?.auto_name ?? true}
                  setAutoName={(on) => void savePref({ auto_name: on }, () => setAutoName(on))}
                  nameFormat={prefs?.name_format ?? '{topic}'}
                  setNameFormat={(name_format) => setPrefs((p) => (p ? { ...p, name_format } : p))}
                  goTo={goTo}
                />
              ) : null)}
            {section === 'library' && <LibrarySection prefs={prefs} />}
            {section === 'privacy' && (
              <PrivacySection
                ai={ai}
                actAi={actAi}
                retention={retention}
                setRetentionView={setRetentionView}
                reminder={prefs?.reminder ?? true}
                setReminder={(on) => void savePref({ reminder: on }, () => setReminder(on))}
              />
            )}
            {section === 'connections' && <ConnectionsSection />}
            {section === 'general' && <GeneralSection prefs={prefs} savePref={(change, work) => void savePref(change, work)} />}
            {section === 'about' && <AboutSection prefs={prefs} />}
          </Sheet>
        )}
      </div>
    </div>
  );
}

export default function Settings() {
  return (
    <Suspense fallback={null}>
      <SettingsPage />
    </Suspense>
  );
}
