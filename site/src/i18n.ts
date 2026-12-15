import en from './i18n/en';
import es from './i18n/es';
import pt from './i18n/pt';
import { link } from './links';

export type Words = typeof en;

const dictionaries = { en, es, pt } satisfies Record<string, Words>;

export type Lang = keyof typeof dictionaries;

export const LANGUAGES: Record<Lang, string> = { en: 'English', es: 'Español', pt: 'Português' };

export const TRANSLATED: Lang[] = ['es', 'pt'];

export const translatedPaths = () => TRANSLATED.map((lang) => ({ params: { lang } }));

const PATHS = { home: '', how: 'how-it-works/', uninstall: 'uninstall/' } as const;

export type Page = keyof typeof PATHS;

export const words = (lang: Lang): Words => dictionaries[lang];

export const pageUrl = (lang: Lang, page: Page) => link(`${lang === 'en' ? '' : `${lang}/`}${PATHS[page]}`);
