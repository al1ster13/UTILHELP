export function formatBytes(bytes: number | null | undefined, digits = 1, lang: string = 'ru'): string {
  const value = Number(bytes ?? 0);
  const units = lang === 'en' ? ['B', 'KB', 'MB', 'GB', 'TB'] : ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'];
  if (!Number.isFinite(value) || value <= 0) return `0 ${units[0]}`;
  let n = value;
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i += 1;
  }
  return i === 0 ? `${Math.round(n)} ${units[i]}` : `${n.toFixed(digits)} ${units[i]}`;
}

export function formatSpeed(bytesPerSec: number, lang: string = 'ru'): string {
  if (!bytesPerSec || bytesPerSec <= 0) return '—';
  return `${formatBytes(bytesPerSec, 1, lang)}/${lang === 'en' ? 's' : 'с'}`;
}

export function formatEta(seconds: number | null | undefined, lang: string = 'ru'): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return '—';
  if (lang === 'en') {
    if (seconds < 60) return `${Math.max(1, Math.round(seconds))} s`;
    const m = Math.floor(seconds / 60);
    const s = Math.round(seconds % 60);
    if (m < 60) return `${m}m ${s.toString().padStart(2, '0')}s`;
    return `${Math.floor(m / 60)}h ${m % 60}m`;
  }
  if (seconds < 60) return `${Math.max(1, Math.round(seconds))} с`;
  const m = Math.floor(seconds / 60);
  const s = Math.round(seconds % 60);
  if (m < 60) return `${m} мин ${s.toString().padStart(2, '0')} с`;
  const h = Math.floor(m / 60);
  return `${h} ч ${m % 60} мин`;
}

export function formatDate(iso: string | null | undefined, lang: string): string {
  if (!iso) return '—';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return new Intl.DateTimeFormat(lang === 'en' ? 'en-GB' : 'ru-RU', {
    day: '2-digit',
    month: 'short',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  }).format(d);
}

export function formatShortDate(iso: string | null | undefined, lang: string): string {
  if (!iso) return '—';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return new Intl.DateTimeFormat(lang === 'en' ? 'en-GB' : 'ru-RU', {
    day: '2-digit',
    month: 'short',
    year: 'numeric',
  }).format(d);
}

// Дата новости: published_at в UTC → локальное время DD.MM.YYYY (опционально со временем), иначе legacy-поле date.
export function formatNewsDate(
  item: { published_at?: string | null; date: string },
  lang: string,
  withTime = false,
): string {
  if (item.published_at) {
    const d = new Date(item.published_at);
    if (!Number.isNaN(d.getTime())) {
      return new Intl.DateTimeFormat(lang === 'en' ? 'en-GB' : 'ru-RU', {
        day: '2-digit',
        month: '2-digit',
        year: 'numeric',
        ...(withTime ? { hour: '2-digit', minute: '2-digit' } : {}),
      }).format(d);
    }
  }
  return item.date;
}

// Время публикации новости для строки под заголовком (дата уже показана в бейдже).
export function formatNewsTime(
  item: { published_at?: string | null },
  lang: string,
): string {
  if (!item.published_at) return '';
  const d = new Date(item.published_at);
  if (Number.isNaN(d.getTime())) return '';
  return new Intl.DateTimeFormat(lang === 'en' ? 'en-GB' : 'ru-RU', {
    hour: '2-digit',
    minute: '2-digit',
  }).format(d);
}

export function timeAgo(iso: string | null | undefined, lang: string): string {
  if (!iso) return lang === 'en' ? 'never' : 'никогда';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '—';
  const diff = Math.max(0, Date.now() - d.getTime());
  const mins = Math.floor(diff / 60000);
  if (mins < 1) return lang === 'en' ? 'just now' : 'только что';
  if (mins < 60) return lang === 'en' ? `${mins} min ago` : `${mins} мин назад`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return lang === 'en' ? `${hours} h ago` : `${hours} ч назад`;
  const days = Math.floor(hours / 24);
  return lang === 'en' ? `${days} d ago` : `${days} дн назад`;
}

export function formatPercent(received: number, total: number | null | undefined): number {
  if (!total || total <= 0) return 0;
  return Math.max(0, Math.min(100, (received / total) * 100));
}

export function initials(name: string): string {
  const parts = name
    .replace(/[()]/g, ' ')
    .split(/[\s\-_.]+/)
    .filter(Boolean);
  if (parts.length === 0) return '?';
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return (parts[0][0] + parts[1][0]).toUpperCase();
}

export function hashHue(text: string): number {
  let hash = 0;
  for (let i = 0; i < text.length; i += 1) hash = (hash * 31 + text.charCodeAt(i)) >>> 0;
  return hash % 360;
}

export function versionLabel(version: string | null | undefined): string {
  if (!version) return '';
  const v = version.trim();
  if (!v || v.toLowerCase() === 'latest') return '';
  return v.startsWith('v') || v.startsWith('V') ? v : `v${v}`;
}

export function isAbsoluteHttpUrl(raw: string | null | undefined): boolean {
  return !!raw && /^https?:\/\//i.test(raw);
}
