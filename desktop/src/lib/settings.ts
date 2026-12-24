// Settings as a list the search can read: every setting with its section, its name, the line that
// explains it and other words people might type for it. Also the one-sentence privacy summary
// at the top of Privacy, made from the choices as they are now. Plain functions, tested with bun.

export type SectionId = 'recording' | 'transcription' | 'summaries' | 'library' | 'privacy' | 'connections' | 'general' | 'about';

export const SECTIONS: { id: SectionId; title: string; lede: string }[] = [
  { id: 'recording', title: 'Recording', lede: 'What Chatterleaf listens to when you record.' },
  { id: 'transcription', title: 'Transcription', lede: 'How speech becomes text: on this computer, unless you choose a service.' },
  { id: 'summaries', title: 'Summaries', lede: 'Which model writes summaries and names, and Ask.' },
  { id: 'library', title: 'Library', lede: 'Where your meetings and models are kept.' },
  { id: 'privacy', title: 'Privacy', lede: 'What leaves this computer, and how long recordings are kept.' },
  { id: 'connections', title: 'Connections', lede: 'Your other devices, and other apps that can read your meetings.' },
  { id: 'general', title: 'General', lede: 'How the window looks, its notifications, and the keys that reach everything.' },
  { id: 'about', title: 'About', lede: 'The version, updates, the licence and the notices.' },
];

export type SettingInfo = { id: string; section: SectionId; label: string; hint: string; words?: string };

/** Every setting, in the order each section shows them */
export const SETTINGS: SettingInfo[] = [
  { id: 'microphone', section: 'recording', label: 'Microphone', hint: 'The microphone to record from.', words: 'mic input device headset' },
  { id: 'system-audio', section: 'recording', label: "Also record the computer's sound", hint: "The other side of calls, or a video playing on this computer.", words: 'system audio speakers call zoom teams loopback' },
  { id: 'speech-model', section: 'transcription', label: 'Speech model', hint: 'The model that turns speech into text, on this computer.', words: 'parakeet whisper download language transcribe' },
  { id: 'confidence-dots', section: 'transcription', label: 'Show unsure words', hint: 'A small dot beside a line the model was unsure of, while recording.', words: 'confidence dots indicator accuracy' },
  { id: 'summary-model', section: 'summaries', label: 'Who writes summaries', hint: 'Used for summaries, names, Ask and the transcript check.', words: 'ai model provider claude openai gemini ollama built-in llm key api' },
  { id: 'model-guide', section: 'summaries', label: 'What suits this computer', hint: 'The models that fit its memory and graphics, and how fast the chosen one is.', words: 'speed test recommended memory graphics slow fast guide' },
  { id: 'auto-summary', section: 'summaries', label: 'Summarise when a recording ends', hint: 'Writes a summary by itself, with the model above.', words: 'automatic auto summary after recording' },
  { id: 'summary-language', section: 'summaries', label: 'Language of summaries', hint: "Each meeting's own language, or always the same one.", words: 'translate german french spanish korean english auto' },
  { id: 'auto-name', section: 'summaries', label: 'Name meetings automatically', hint: 'A meeting with its first, dated name gets one from its topic.', words: 'title rename naming' },
  { id: 'name-format', section: 'summaries', label: 'Name format', hint: 'How an automatic name is put together: its topic, date and time.', words: 'title rename naming date topic template' },
  { id: 'recordings-folder', section: 'library', label: 'Recordings', hint: 'Audio and transcripts, one folder per meeting.', words: 'folder location disk storage files finder' },
  { id: 'models-folder', section: 'library', label: 'Speech models', hint: 'Downloaded models, used by both apps.', words: 'folder location disk storage' },
  { id: 'library-file', section: 'library', label: 'Meeting library', hint: 'Titles, summaries, notes and people, in one file.', words: 'database sqlite folder location backup' },
  { id: 'cloud', section: 'privacy', label: 'Send to cloud services', hint: 'Off: summaries and Ask can only use models on this computer.', words: 'internet online upload openai claude privacy' },
  { id: 'retention', section: 'privacy', label: 'Keep recordings', hint: 'Only the audio is deleted. Transcripts, summaries and notes stay.', words: 'delete audio retention storage space days' },
  { id: 'reminder', section: 'privacy', label: 'Remind me to tell people', hint: 'A short note when a recording starts: let everyone know they are recorded.', words: 'consent notice law permission' },
  { id: 'first-run', section: 'privacy', label: 'What Chatterleaf is for', hint: 'The notice from the first start.', words: 'personal use welcome first run notice work' },
  { id: 'sync', section: 'connections', label: 'Sync with my other devices', hint: 'Meetings, folders and people shared with the iPhone, the iPad and other computers.', words: 'icloud vault iphone ipad phone library share devices folder' },
  { id: 'markdown-export', section: 'connections', label: 'Copy meetings as Markdown', hint: 'One file per meeting for Obsidian or any notes app.', words: 'obsidian export notes md files folder' },
  { id: 'claude-connector', section: 'connections', label: 'Let Claude read my meetings', hint: 'Claude Desktop can search and read your meetings, never change them.', words: 'mcp connector anthropic assistant claude desktop config' },
  { id: 'appearance', section: 'general', label: 'Appearance', hint: 'Light, dark, or as the system is.', words: 'theme dark mode light colour color night' },
  { id: 'text-size', section: 'general', label: 'Text size', hint: 'Everything in the window larger or smaller.', words: 'font zoom bigger smaller accessibility read' },
  { id: 'less-motion', section: 'general', label: 'Less motion', hint: 'Pages appear without the paper unfolding.', words: 'animation reduce motion accessibility' },
  { id: 'notifications', section: 'general', label: 'Notify me when a recording starts and ends', hint: 'A system notification, without the name of the meeting.', words: 'notification alert banner sound' },
  { id: 'close-window', section: 'general', label: 'Closing the window', hint: 'Chatterleaf keeps running in the menu bar.', words: 'tray menu bar background quit' },
  { id: 'keys', section: 'general', label: 'Keys', hint: 'The keys that reach everything.', words: 'keyboard shortcuts accessibility tab' },
  // ===== AE5b =====
  { id: 'transcript-only', section: 'recording', label: 'Transcript only: do not save audio', hint: 'Saves the words and no audio file.', words: 'no audio privacy consent words only' },
  { id: 'save-folder', section: 'recording', label: 'Save recordings in', hint: 'The folder new recordings go into.', words: 'folder location disk storage icloud dropbox onedrive' },
  { id: 'meeting-language', section: 'transcription', label: 'Language of your meetings', hint: 'Told to Whisper models; Parakeet finds it by itself.', words: 'language german french spanish japanese whisper' },
  { id: 'version', section: 'about', label: 'Version', hint: 'The version of Chatterleaf on this computer.', words: 'about release number' },
  { id: 'updates', section: 'about', label: 'Updates', hint: 'Asks for a newer version only when you press the button. Nothing is installed until you choose.', words: 'update upgrade new version check install restart' },
  { id: 'daily-check', section: 'about', label: 'Check once a day', hint: 'Off unless you turn it on: asks for a newer version once a day, when Chatterleaf starts.', words: 'update automatic daily install restart' },
  { id: 'licence', section: 'about', label: 'Licence', hint: 'Free software: you may read, change and share it.', words: 'license agpl open source' },
  { id: 'notices', section: 'about', label: 'Third-party notices', hint: 'The software and models Chatterleaf uses, with their licences.', words: 'credits mit licenses attribution open source' },
  // ===== AE6 package 5 =====
  { id: 'speaker-model', section: 'transcription', label: 'Speaker model', hint: 'Tells voices apart, so Detect speakers can say who spoke each line.', words: 'speakers voices who spoke diarization people download' },
  { id: 'detect-on-save', section: 'transcription', label: 'Detect speakers when a recording ends', hint: 'Works out who spoke each line right after a recording is saved.', words: 'speakers voices who spoke diarization automatic' },
  // ===== Parity: recording =====
  { id: 'sound-check', section: 'recording', label: 'Check the sound', hint: 'See how loud the microphone and the computer are.', words: 'level meter volume test microphone speakers headphones output' },
  { id: 'storage-lists', section: 'privacy', label: 'Audio still here, and why', hint: 'Recordings without a meeting, and audio kept or still to be deleted.', words: 'storage disk space unmanaged orphan pending kept' },
  // ===== Parity: speech engines and settings =====
  { id: 'live-service', section: 'transcription', label: 'Who writes down live recordings', hint: 'This computer, or Soniox, which is sent the sound.', words: 'soniox cloud service api key online' },
  { id: 'speech-prices', section: 'transcription', label: 'What such services cost', hint: 'Speech services compared by the hour.', words: 'price sheet cost deepgram assemblyai groq soniox compare' },
  { id: 'live-preview', section: 'recording', label: 'Show words as they are spoken', hint: 'Lighter words appear about once a second.', words: 'live preview partial instant transcript' },
  { id: 'keep-model-ready', section: 'recording', label: 'Keep the speech model ready', hint: 'The next recording starts showing words sooner.', words: 'memory load fast quick start' },
];

const fold = (s: string) => s.toLocaleLowerCase().normalize('NFKD').replace(/[\u0300-\u036f]/g, '');

/**
 * Settings that match what was typed, best first: every typed word must start a word of the
 * setting's name, explanation, section or other words. Names that match come before the rest.
 */
export function searchSettings(query: string): SettingInfo[] {
  const typed = fold(query).split(/\s+/).filter(Boolean);
  if (typed.length === 0) return [];
  const title = (id: SectionId) => SECTIONS.find((s) => s.id === id)?.title ?? '';
  const scored: { s: SettingInfo; score: number; order: number }[] = [];
  SETTINGS.forEach((s, order) => {
    const name = fold(s.label).split(/[^\p{L}\p{N}]+/u);
    const all = fold(`${s.label} ${s.hint} ${s.words ?? ''} ${title(s.section)}`).split(/[^\p{L}\p{N}]+/u);
    if (!typed.every((t) => all.some((w) => w.startsWith(t)))) return;
    const inName = typed.filter((t) => name.some((w) => w.startsWith(t))).length;
    scored.push({ s, score: inName, order });
  });
  return scored.sort((a, b) => b.score - a.score || a.order - b.order).map((x) => x.s);
}

/** Which sections hold at least one match */
export function sectionsWith(matches: SettingInfo[]): Set<SectionId> {
  return new Set(matches.map((m) => m.section));
}

// The privacy sentence

export type Part = { text: string; setting?: string };

export type PrivacyFacts = {
  /** The summary provider's saved id, or null when none was chosen */
  provider: string | null;
  providerLabel: string | null;
  /** The provider sends to a company's servers */
  providerCloud: boolean;
  allowCloud: boolean;
  /** The stored retention choice ("keep", "d7"...) */
  retention: string | null;
  /** The address of the model server, for a server-based provider (Ollama, a custom server) */
  endpoint: string | null;
  /** The Ollama on this computer passes the chosen model's work on to Ollama's own servers */
  modelInCloud?: boolean;
  /** Both the summary and the recordings settings were read */
  loaded: boolean;
  /** Live recordings are sent to this service ("Soniox"), or null */
  soundTo?: string | null;
};

/** True when an address names this computer: localhost, 127.x.x.x or ::1 */
export function isLoopback(address: string): boolean {
  let host: string;
  try {
    host = new URL(address).hostname.toLowerCase();
  } catch {
    return false;
  }
  host = host.replace(/^\[|\]$/g, '');
  return host === 'localhost' || host.endsWith('.localhost') || host === '::1' || /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host);
}

/** Where a server-based provider is, for the sentence */
function hostOf(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

const COMPANY: Record<string, string> = {
  claude: 'Anthropic',
  openai: 'OpenAI',
  gemini: 'Google',
  groq: 'Groq',
  openrouter: 'OpenRouter',
};

const KEEPS: Record<string, string> = {
  keep: 'recordings are kept until you delete them',
  d30: 'recordings keep their audio for 30 days',
  d14: 'recordings keep their audio for 14 days',
  d7: 'recordings keep their audio for 7 days',
  h24: 'recordings keep their audio for 24 hours',
  off: 'audio is deleted once the transcript is saved, unless speakers are still to be found or there is no transcript',
};

/** One sentence saying what leaves the computer; each part links to the setting behind it */
export function privacySentence(f: PrivacyFacts): Part[] {
  if (!f.loaded) {
    return [{ text: 'Your privacy settings could not be read, so this summary is not shown. Each setting below says what it does.' }];
  }
  const parts: Part[] = f.soundTo
    ? [{ text: 'The sound of live recordings ' }, { text: `goes to ${f.soundTo}`, setting: 'live-service' }, { text: ' to be turned into text, ' }]
    : [{ text: 'Speech is turned into text ' }, { text: 'on this computer', setting: 'speech-model' }, { text: ', ' }];
  // A model server on another computer receives the transcript, cloud switch or not
  const remote = !f.providerCloud && f.endpoint !== null && !isLoopback(f.endpoint);
  if (!f.provider) parts.push({ text: 'summaries are not set up yet', setting: 'summary-model' });
  else if (f.providerCloud && f.allowCloud) {
    const company = COMPANY[f.provider] ?? f.providerLabel ?? 'the service';
    parts.push({ text: `summaries, names, Ask and the transcript check use ${f.providerLabel ?? company}, so the transcript goes to ${company}`, setting: 'summary-model' });
  } else if (f.providerCloud || (f.modelInCloud && !f.allowCloud)) parts.push({ text: `summaries wait until cloud services are allowed`, setting: 'summary-model' });
  else if (remote) {
    parts.push({ text: `summaries, names, Ask and the transcript check use the model server at ${hostOf(f.endpoint!)}, so the transcript leaves this computer`, setting: 'summary-model' });
  } else if (f.modelInCloud) {
    parts.push({ text: 'summaries, names, Ask and the transcript check use a model in Ollama\u2019s cloud, so the transcript goes there', setting: 'summary-model' });
  } else parts.push({ text: `summaries are written on this computer`, setting: 'summary-model' });
  parts.push({ text: ', ' }, { text: KEEPS[f.retention ?? ''] ?? 'recordings are kept until you delete them', setting: 'retention' }, { text: ', and ' });
  if (remote) parts.push({ text: f.allowCloud ? 'cloud services are allowed too' : 'no cloud service is used', setting: 'cloud' }, { text: '.' });
  else parts.push({ text: f.allowCloud ? 'cloud services are allowed' : 'nothing is sent to cloud services', setting: 'cloud' }, { text: '.' });
  return parts;
}

/** What turning cloud services on allows, asked before it is done */
export const CLOUD_ASK = [
  'When you ask a cloud model for a summary, a name, an answer, topics or a transcript check, the meeting\u2019s transcript and your notes go to that company.',
  'Some of it happens by itself when a recording ends: a meeting with its first, dated name gets one from its topic, and a summary is written if you turned that on. Both have a switch under Summaries: Name meetings automatically, and Summarise when a recording ends.',
  'Nothing is sent unless a cloud service is chosen. If you choose Soniox under Transcription, the sound of your live recordings goes there too.',
];

/** The sentence as plain text (for tests and screen readers) */
export const sentenceText = (parts: Part[]) => parts.map((p) => p.text).join('');

// Retention choices, common first

export const RETENTION_CHOICES: { value: string; label: string; hint: string; short: string }[] = [
  { value: 'keep', label: 'Until I delete them', hint: 'Nothing is deleted for you.', short: 'until you delete them' },
  { value: 'd30', label: 'For 30 days', hint: 'Then the audio goes; the transcript stays.', short: 'for 30 days' },
  { value: 'd14', label: 'For 14 days', hint: 'Then the audio goes; the transcript stays.', short: 'for 14 days' },
  { value: 'd7', label: 'For 7 days', hint: 'Then the audio goes; the transcript stays.', short: 'for 7 days' },
  { value: 'h24', label: 'For 24 hours', hint: 'Then the audio goes; the transcript stays.', short: 'for 24 hours' },
  { value: 'off', label: 'Only until the transcript is saved', hint: 'No audio is kept, a few minutes after each recording.', short: 'only until the transcript is saved' },
];

// Small choices kept in this window's storage, under the earlier app's names

export const CONFIDENCE_KEY = 'showConfidenceIndicator';

export function readFlag(key: string, fallback: boolean): boolean {
  try {
    const v = localStorage.getItem(key);
    return v === null ? fallback : v === 'true';
  } catch {
    return fallback;
  }
}

export function writeFlag(key: string, on: boolean): void {
  try {
    localStorage.setItem(key, on ? 'true' : 'false');
  } catch {
    // This visit only
  }
}

/** An address on another computer without encryption (this computer's own needs none) */
export function unencrypted(address: string): boolean {
  try {
    const u = new URL(address.trim());
    return u.protocol === 'http:' && !/^(localhost|.+\.localhost|127\.[\d.]+|\[::1\])$/.test(u.hostname);
  } catch {
    return false;
  }
}
