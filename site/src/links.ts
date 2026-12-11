export const GITHUB = 'https://github.com/dguzt/twiins';
export const DOWNLOAD = `${GITHUB}/releases/latest/download/Twiins.dmg`;

export const link = (path: string) => `${import.meta.env.BASE_URL.replace(/\/$/, '')}/${path}`;
