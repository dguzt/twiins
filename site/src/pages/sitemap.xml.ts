import type { APIRoute } from 'astro';
import { LANGUAGES, pageUrl, type Lang, type Page } from '../i18n';

const pages: Page[] = ['home', 'how', 'uninstall'];
const languages = Object.keys(LANGUAGES) as Lang[];

export const GET: APIRoute = ({ site }) => {
  const absolute = (lang: Lang, page: Page) => new URL(pageUrl(lang, page), site).href;
  const alternates = (page: Page) => [
    ...languages.map((lang) => `    <xhtml:link rel="alternate" hreflang="${lang}" href="${absolute(lang, page)}"/>`),
    `    <xhtml:link rel="alternate" hreflang="x-default" href="${absolute('en', page)}"/>`,
  ].join('\n');
  const urls = pages.flatMap((page) => languages.map((lang) => `  <url>\n    <loc>${absolute(lang, page)}</loc>\n${alternates(page)}\n  </url>`));
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${urls.join('\n')}
</urlset>
`;
  return new Response(xml, { headers: { 'Content-Type': 'application/xml' } });
};
