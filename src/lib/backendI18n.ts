import type { Lang } from './types';

// Локализует служебные тосты, которые ядро формирует на русском.
// Ошибки дополнительно прогоняются через humanizeError в обработчике события.
export function localizeBackendToast(lang: Lang, title: string, message: string): { title: string; message: string } {
  const hyperHandoff = message.match(/^«(.+)» передано в HyperDownload \(GID (.+)\)\.$/);
  if (hyperHandoff) {
    return {
      title,
      message: lang === 'en'
        ? `“${hyperHandoff[1]}” sent to HyperDownload (Download ID ${hyperHandoff[2]}).`
        : `«${hyperHandoff[1]}» передано в HyperDownload (ID загрузки ${hyperHandoff[2]}).`,
    };
  }
  if (lang !== 'en') return { title, message };
  const titles: Record<string, string> = {
    'Сервер UTILHELP': 'UTILHELP server',
    'Сканирование': 'Scan',
    'Драйверы': 'Drivers',
    'Библиотека': 'Library',
    'Установка': 'Installation',
    'Загрузка': 'Download',
    'Каталог': 'Catalog',
    'Обновление': 'Update',
    'Обновление каталога': 'Catalog update',
    'Обновление драйверов': 'Driver update',
    'Обновление UTILHELP': 'UTILHELP update',
    'Новости': 'News',
    'Интеграции': 'Integrations',
    'Настройки': 'Settings',
  };
  let outTitle = titles[title] ?? title;
  let outMessage = message;
  const prefix = (from: string, to: string) => {
    if (outMessage.startsWith(from)) outMessage = to + outMessage.slice(from.length);
  };
  prefix('Не удалось обновить данные с сервера: ', 'Could not refresh data from the server: ');
  outMessage = outMessage.replace('. Показаны кэш или встроенные данные.', '. Showing saved or built-in data.');
  if (outMessage.startsWith('Некорректный адрес сервера «')) {
    outMessage = outMessage
      .replace('Некорректный адрес сервера «', 'Invalid server address “')
      .replace('»: используется встроенный каталог.', '”: using the built-in catalog.');
  }
  prefix('Файл скачан, но метаданные не сохранены: ', 'File downloaded, but metadata was not saved: ');
  prefix('Не удалось запустить установщик: ', 'Could not launch the installer: ');
  prefix('Начата загрузка: ', 'Download started: ');
  prefix('Файл удалён: ', 'File deleted: ');
  prefix('Файл распакован: ', 'Archive extracted: ');
  prefix('Каталог обновлён: ', 'Catalog updated: ');
  prefix('Найдено обновление: ', 'Update found: ');
  prefix('Доступно обновление: ', 'Update available: ');
  prefix('Инструмент зарегистрирован: ', 'Tool registered: ');
  prefix('Регистрация инструмента удалена', 'Tool unregistered');
  prefix('Установка драйверов отменена', 'Driver update cancelled');
  prefix('Обновление драйверов отменено', 'Driver update cancelled');
  prefix('Загрузка обновления отменена пользователем', 'Update download cancelled by user');
  prefix('Загрузка обновления отменена', 'Update download cancelled');
  prefix('Обновление драйверов уже выполняется', 'Driver update is already running');
  prefix('Уже выполняется', 'Already in progress:');
  prefix('Превышен таймаут', 'Operation timed out');
  prefix(
    'rustyfiles не найден — папка открыта в Проводнике. Путь можно указать в настройках.',
    'rustyfiles not found — the folder was opened in Explorer. You can set its path in Settings.',
  );
  if (outMessage.startsWith('«') && outMessage.includes('» передано в HyperDownload (GID ')) {
    outMessage = `“${outMessage.slice(1).replace('» передано в HyperDownload (GID ', '” sent to HyperDownload (Download ID ')}`;
  }
  return { title: outTitle, message: outMessage };
}

/** Проверяет, что state прогресса/текст ошибки означает штатную отмену пользователем, а не сбой. */
export function isCancellationText(text: string | null | undefined): boolean {
  if (!text) return false;
  const lower = text.toLowerCase();
  return lower.includes('отменен') || lower.includes('отменён') || lower.includes('cancelled') || lower.includes('canceled');
}

export function isAppUpdateCancelState(state: string | null | undefined): boolean {
  return !!state && state.toLowerCase().startsWith('error') && isCancellationText(state);
}
