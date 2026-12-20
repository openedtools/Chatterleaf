// The language a recording is held in (plan AE5b): "Automatic" lets the model find it. Parakeet
// always finds it itself and knows 25 European languages; Whisper is told the language when one
// is chosen and knows about 100. The choice is remembered in the window, under the earlier app's
// key (`primaryLanguage`, "auto" by default). Plain functions, tested with bun.

export const LANGUAGE_KEY = 'primaryLanguage';
export const AUTO = 'auto';

/** Languages offered by name; Whisper knows more, these are the ones people usually pick */
export const LANGUAGES: { code: string; name: string }[] = [
  { code: 'en', name: 'English' },
  { code: 'de', name: 'German' },
  { code: 'fr', name: 'French' },
  { code: 'es', name: 'Spanish' },
  { code: 'it', name: 'Italian' },
  { code: 'pt', name: 'Portuguese' },
  { code: 'nl', name: 'Dutch' },
  { code: 'sv', name: 'Swedish' },
  { code: 'da', name: 'Danish' },
  { code: 'fi', name: 'Finnish' },
  { code: 'pl', name: 'Polish' },
  { code: 'cs', name: 'Czech' },
  { code: 'sk', name: 'Slovak' },
  { code: 'hu', name: 'Hungarian' },
  { code: 'ro', name: 'Romanian' },
  { code: 'bg', name: 'Bulgarian' },
  { code: 'hr', name: 'Croatian' },
  { code: 'sl', name: 'Slovenian' },
  { code: 'el', name: 'Greek' },
  { code: 'et', name: 'Estonian' },
  { code: 'lv', name: 'Latvian' },
  { code: 'lt', name: 'Lithuanian' },
  { code: 'mt', name: 'Maltese' },
  { code: 'uk', name: 'Ukrainian' },
  { code: 'ru', name: 'Russian' },
  { code: 'tr', name: 'Turkish' },
  { code: 'ar', name: 'Arabic' },
  { code: 'he', name: 'Hebrew' },
  { code: 'hi', name: 'Hindi' },
  { code: 'zh', name: 'Chinese' },
  { code: 'ja', name: 'Japanese' },
  { code: 'ko', name: 'Korean' },
  { code: 'th', name: 'Thai' },
  { code: 'vi', name: 'Vietnamese' },
  { code: 'id', name: 'Indonesian' },
  { code: 'no', name: 'Norwegian' },
];

type Store = Pick<Storage, 'getItem' | 'setItem'>;
const local = (): Store | null => (typeof window === 'undefined' ? null : window.localStorage);

/** The remembered language: a code from the list, or "auto" */
export function readLanguage(store: Store | null = local()): string {
  const v = store?.getItem(LANGUAGE_KEY) ?? AUTO;
  return LANGUAGES.some((l) => l.code === v) ? v : AUTO;
}

export function writeLanguage(code: string, store: Store | null = local()): void {
  store?.setItem(LANGUAGE_KEY, LANGUAGES.some((l) => l.code === code) ? code : AUTO);
}

export function languageName(code: string): string {
  return LANGUAGES.find((l) => l.code === code)?.name ?? 'Automatic';
}

/**
 * What to say about a language with the model that will transcribe: nothing when it fits; that
 * Parakeet finds the language itself; or that the model does not know it and Whisper does
 * (`languages` is the model's list, or null for Whisper's hundred).
 */
export function languageAdvice(code: string, engine: 'parakeet' | 'whisper', languages: string[] | null): string | null {
  if (code === AUTO) return null;
  if (languages && !languages.includes(code))
    return `The chosen speech model does not know ${languageName(code)}. Download a Whisper model under Settings, Transcription, and choose it.`;
  if (engine === 'parakeet') return 'Parakeet finds the language by itself, so this choice only matters with a Whisper model.';
  return null;
}

/** The language sent to the core for a recording: a code, or null for automatic */
export function languageForEngine(code: string, engine: 'parakeet' | 'whisper'): string | null {
  return code === AUTO || engine === 'parakeet' ? null : code;
}
