import { describe, expect, it } from 'vitest';
import { isManualDownload, manualDownloadUrl } from './manualDownload';

describe('manualDownloadUrl', () => {
  it('отправляет AMD Adrenalin и Ryzen Master на официальные страницы AMD', () => {
    expect(manualDownloadUrl({ id: 'amd-adrenalin', homepage: null })).toBe(
      'https://www.amd.com/en/support/download/drivers.html',
    );
    expect(manualDownloadUrl({ id: 'amd-ryzen-master', homepage: null })).toBe(
      'https://www.amd.com/en/products/software/ryzen-master.html',
    );
    expect(isManualDownload({ id: 'amd-adrenalin', homepage: null })).toBe(true);
  });

  it('использует корректный homepage позиции и игнорирует небезопасный URL', () => {
    expect(
      manualDownloadUrl({ id: 'amd-adrenalin', homepage: 'https://www.amd.com/en/support' }),
    ).toBe('https://www.amd.com/en/support');
    expect(
      manualDownloadUrl({ id: 'amd-ryzen-master', homepage: 'javascript:alert(1)' }),
    ).toBe('https://www.amd.com/en/products/software/ryzen-master.html');
  });

  it('не трогает обычные автоматически загружаемые позиции', () => {
    expect(manualDownloadUrl({ id: 'nvidia-app', homepage: 'https://www.nvidia.com/' })).toBeNull();
    expect(isManualDownload({ id: 'vcredist-x64', homepage: null })).toBe(false);
  });
});
