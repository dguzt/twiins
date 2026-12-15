export const GITHUB = 'https://github.com/dguzt/twiins';
export const DOWNLOAD = `${GITHUB}/releases/latest/download/Twiins.dmg`;

export const downloadLink = (from: string, lang: string) => `${import.meta.env.BASE_URL}download?from=${from}&lang=${lang}`;

export const link = (path: string) => `${import.meta.env.BASE_URL.replace(/\/$/, '')}/${path}`;
