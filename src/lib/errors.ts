import { t } from './i18n';
import type { Lang } from './types';

export interface HumanError {
  /** Понятный пользователю текст без технических подробностей. */
  message: string;
  /** Исходный технический текст — показывается только в блоке «Подробности». */
  details?: string;
}

const RULES: Array<[RegExp, string]> = [
  // Правила драйверов — первыми: UAC/права администратора важнее общей сети и «файл не найден».
  [/прав(а|ами) администратора|uac|отмен(е|ё)но пользователем|administrator|elevated|access.*denied/i, 'drivers.error.admin'],
  [/Download-Incomplete|AMD.*(вручную|сторонн)|AMD does not allow automatic/i, 'error.manualDownload'],
  [/sha-?256|контрольн(ая|ой) сумм|checksum/i, 'error.checksum'],
  [/установщик не найден|в релизе нет установщика|installer.*not found/i, 'error.installerMissing'],
  [/обрыв загрузки|download interrupted|unexpected eof/i, 'error.updateInterrupted'],
  [/не удалось скачать обновление|could not download (the )?update|failed to download update/i, 'error.updateDownload'],
  [/сеть недоступна|network|dns|failed to lookup|connection (refused|reset|timed out)|timed out|timeout|error sending request|connect error|econn/i, 'error.network'],
  [/уже выполняется|already (running|in progress|started)/i, 'error.busy'],
  [/не удалось найти ссылку|could not find a (download )?link|no download link/i, 'error.noLink'],
  [/недопустимый путь|invalid (file )?path/i, 'error.invalidPath'],
  [/некорректный адрес сервера|invalid server (address|url)/i, 'error.serverAddress'],
  [/не удалось обновить (данные|каталог) с сервера|could not refresh (data|the catalog)/i, 'error.serverRefresh'],
  [/\bhttp\s+\d{3}\b|http status/i, 'error.http'],
  [/файл не найден|file not found|not found/i, 'error.fileNotFound'],
  // Общая ошибка установки драйвера — последней, чтобы не перекрывать более точные причины выше.
  [/не удалось установить драйвер|driver installation failed/i, 'drivers.error.install'],
];

/**
 * Превращает ошибку ядра в человеческий текст.
 * Известные русские сообщения ядра переводятся и в EN-режиме; сырой текст остаётся только в «Подробностях».
 */
export function humanizeError(lang: Lang, raw: string | null | undefined): HumanError {
  const text = (raw ?? '').trim();
  if (!text) return { message: t(lang, 'error.generic') };
  for (const [pattern, key] of RULES) {
    if (pattern.test(text)) {
      const message = t(lang, key);
      return message === text ? { message } : { message, details: text };
    }
  }
  if (lang === 'ru') return { message: text };
  // В английском интерфейсе не показываем непереведённый русский техтекст в основной строке.
  if (/[А-Яа-яЁё]/.test(text)) {
    return { message: t(lang, 'error.generic'), details: text };
  }
  return { message: text };
}
