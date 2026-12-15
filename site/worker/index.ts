const DMG = 'https://github.com/dguzt/twiins/releases/latest/download/Twiins.dmg';
const NOT_A_PERSON = /bot|crawl|spider|preview|fetch|curl|wget|python|headless/i;

interface DataPoint { indexes: string[]; blobs: string[]; doubles: number[] }
interface Env { DOWNLOADS: { writeDataPoint(point: DataPoint): void } }
type CountryRequest = Request & { cf?: { country?: string } };

export default {
  fetch(request: CountryRequest, env: Env): Response {
    const url = new URL(request.url);
    if (url.pathname !== '/download') return new Response('Not found', { status: 404 });
    if (!NOT_A_PERSON.test(request.headers.get('user-agent') ?? '')) {
      env.DOWNLOADS.writeDataPoint({
        indexes: ['dmg'],
        blobs: [
          url.searchParams.get('from') ?? 'direct',
          url.searchParams.get('lang') ?? '',
          request.cf?.country ?? '',
          new URL(request.headers.get('referer') ?? 'about:blank').pathname,
        ],
        doubles: [1],
      });
    }
    return Response.redirect(DMG, 302);
  },
};
