import { useEffect, useState } from 'react';
import {
  si7zip,
  siAmd,
  siAudacity,
  siBattledotnet,
  siBitwarden,
  siBlender,
  siBrave,
  siDiscord,
  siDotnet,
  siEpicgames,
  siFirefoxbrowser,
  siFoobar2000,
  siGimp,
  siGit,
  siGithub,
  siGogdotcom,
  siGooglechrome,
  siInkscape,
  siIntel,
  siKeepassxc,
  siKrita,
  siLibreoffice,
  siMsi,
  siNotepadplusplus,
  siNvidia,
  siObsidian,
  siObsstudio,
  siOpera,
  siOperagx,
  siQbittorrent,
  siSharex,
  siSpotify,
  siSteam,
  siTelegram,
  siTorbrowser,
  siUbisoft,
  siUtorrent,
  siVivaldi,
  siVlcmediaplayer,
  siThunderbird,
  siLibrewolf,
  siZoom,
  siWhatsapp,
  siSignal,
  siViber,
  siMpv,
  siKdenlive,
  siDavinciresolve,
  siFigma,
  siRockstargames,
  siRiotgames,
  siRazer,
  siSteelseries,
  siJetbrains,
  siNodedotjs,
  siPython,
  siDocker,
  siPostman,
  siDbeaver,
  siSqlite,
  siWireshark,
  siMalwarebytes,
  siCryptomator,
  siWireguard,
  siTailscale,
  siProtonvpn,
  siCloudflare,
  siOnlyoffice,
  siJoplin,
  siVulkan,
} from 'simple-icons';
import { hashHue, initials } from '../lib/format';
import appIcon from '../assets/icon.svg';

interface Glyph {
  hex: string;
  path: string;
  title?: string;
}

const BRANDS: Record<string, Glyph> = {
  chrome: siGooglechrome,
  operagx: siOperagx,
  opera: siOpera,
  qbittorrent: siQbittorrent,
  vlc: siVlcmediaplayer,
  brave: siBrave,
  vivaldi: siVivaldi,
  torbrowser: siTorbrowser,
  '7zip': si7zip,
  utorrent: siUtorrent,
  libreoffice: siLibreoffice,
  notepadpp: siNotepadplusplus,
  foobar2000: siFoobar2000,
  gimp: siGimp,
  inkscape: siInkscape,
  krita: siKrita,
  obsidian: siObsidian,
  msiafterburner: siMsi,
  steam: siSteam,
  epicgames: siEpicgames,
  battlenet: siBattledotnet,
  ubisoft: siUbisoft,
  goggalaxy: siGogdotcom,
  amd: siAmd,
  intel: siIntel,
  nvidia: siNvidia,
  dotnet: siDotnet,
  obsstudio: siObsstudio,
  sharex: siSharex,
  firefox: siFirefoxbrowser,
  audacity: siAudacity,
  spotify: siSpotify,
  telegram: siTelegram,
  discord: siDiscord,
  bitwarden: siBitwarden,
  keepassxc: siKeepassxc,
  git: siGit,
  github: siGithub,
  blender: siBlender,
  thunderbird: siThunderbird,
  librewolf: siLibrewolf,
  zoom: siZoom,
  whatsapp: siWhatsapp,
  signal: siSignal,
  viber: siViber,
  mpv: siMpv,
  kdenlive: siKdenlive,
  davinciresolve: siDavinciresolve,
  figma: siFigma,
  rockstargames: siRockstargames,
  riotgames: siRiotgames,
  razer: siRazer,
  steelseries: siSteelseries,
  jetbrains: siJetbrains,
  nodedotjs: siNodedotjs,
  python: siPython,
  docker: siDocker,
  postman: siPostman,
  dbeaver: siDbeaver,
  sqlite: siSqlite,
  wireshark: siWireshark,
  malwarebytes: siMalwarebytes,
  cryptomator: siCryptomator,
  wireguard: siWireguard,
  tailscale: siTailscale,
  protonvpn: siProtonvpn,
  cloudflare: siCloudflare,
  onlyoffice: siOnlyoffice,
  joplin: siJoplin,
  vulkan: siVulkan,
  // Глифы из simple-icons@12 (удалены из v16 по требованиям правообладателей).
  visualstudiocode: {
    hex: '007ACC',
    title: 'Visual Studio Code',
    path: 'M23.15 2.587L18.21.21a1.494 1.494 0 0 0-1.705.29l-9.46 8.63-4.12-3.128a.999.999 0 0 0-1.276.057L.327 7.261A1 1 0 0 0 .326 8.74L3.899 12 .326 15.26a1 1 0 0 0 .001 1.479L1.65 17.94a.999.999 0 0 0 1.276.057l4.12-3.128 9.46 8.63a1.492 1.492 0 0 0 1.704.29l4.942-2.377A1.5 1.5 0 0 0 24 20.06V3.939a1.5 1.5 0 0 0-.85-1.352zm-5.146 14.861L10.826 12l7.178-5.448v10.896z',
  },
  microsoft: {
    hex: '0078D4',
    title: 'Microsoft',
    path: 'M0 0v11.408h11.408V0zm12.594 0v11.408H24V0zM0 12.594V24h11.408V12.594zm12.594 0V24H24V12.594z',
  },
  oracle: {
    hex: 'F80000',
    title: 'Oracle',
    path: 'M16.412 4.412h-8.82a7.588 7.588 0 0 0-.008 15.176h8.828a7.588 7.588 0 0 0 0-15.176zm-.193 12.502H7.786a4.915 4.915 0 0 1 0-9.828h8.433a4.914 4.914 0 1 1 0 9.828z',
  },
  microsoftedge: {
    hex: '0078D4',
    title: 'Microsoft Edge',
    path: 'M21.86 17.86q.14 0 .25.12.1.13.1.25t-.11.33l-.32.46-.43.53-.44.5q-.21.25-.38.42l-.22.23q-.58.53-1.34 1.04-.76.51-1.6.91-.86.4-1.74.64t-1.67.24q-.9 0-1.69-.28-.8-.28-1.48-.78-.68-.5-1.22-1.17-.53-.66-.92-1.44-.38-.77-.58-1.6-.2-.83-.2-1.67 0-1 .32-1.96.33-.97.87-1.8.14.95.55 1.77.41.82 1.02 1.5.6.68 1.38 1.21.78.54 1.64.9.86.36 1.77.56.92.2 1.8.2 1.12 0 2.18-.24 1.06-.23 2.06-.72l.2-.1.2-.05zm-15.5-1.27q0 1.1.27 2.15.27 1.06.78 2.03.51.96 1.24 1.77.74.82 1.66 1.4-1.47-.2-2.8-.74-1.33-.55-2.48-1.37-1.15-.83-2.08-1.9-.92-1.07-1.58-2.33T.36 14.94Q0 13.54 0 12.06q0-.81.32-1.49.31-.68.83-1.23.53-.55 1.2-.96.66-.4 1.35-.66.74-.27 1.5-.39.78-.12 1.55-.12.7 0 1.42.1.72.12 1.4.35.68.23 1.32.57.63.35 1.16.83-.35 0-.7.07-.33.07-.65.23v-.02q-.63.28-1.2.74-.57.46-1.05 1.04-.48.58-.87 1.26-.38.67-.65 1.39-.27.71-.42 1.44-.15.72-.15 1.38zM11.96.06q1.7 0 3.33.39 1.63.38 3.07 1.15 1.43.77 2.62 1.93 1.18 1.16 1.98 2.7.49.94.76 1.96.28 1 .28 2.08 0 .89-.23 1.7-.24.8-.69 1.48-.45.68-1.1 1.22-.64.53-1.45.88-.54.24-1.11.36-.58.13-1.16.13-.42 0-.97-.03-.54-.03-1.1-.12-.55-.1-1.05-.28-.5-.19-.84-.5-.12-.09-.23-.24-.1-.16-.1-.33 0-.15.16-.35.16-.2.35-.5.2-.28.36-.68.16-.4.16-.95 0-1.06-.4-1.96-.4-.91-1.06-1.64-.66-.74-1.52-1.28-.86-.55-1.79-.89-.84-.3-1.72-.44-.87-.14-1.76-.14-1.55 0-3.06.45T.94 7.55q.71-1.74 1.81-3.13 1.1-1.38 2.52-2.35Q6.68 1.1 8.37.58q1.7-.52 3.58-.52Z',
  },
};

/** Алиасы slug'ов из URL simpleicons CDN (и старых ключей) к локальным глифам. */
const BRAND_ALIASES: Record<string, string> = {
  obsstudio: 'obsstudio',
  obs: 'obsstudio',
  sharex: 'sharex',
  firefox: 'firefox',
  firefoxbrowser: 'firefox',
  visualstudiocode: 'visualstudiocode',
  vscode: 'visualstudiocode',
  microsoft: 'microsoft',
  microsoftedge: 'microsoftedge',
  edge: 'microsoftedge',
  oracle: 'oracle',
  java: 'oracle',
  vcredist: 'microsoft',
  powertoys: 'microsoft',
  keepassxc: 'keepassxc',
  battlenet: 'battlenet',
  goggalaxy: 'goggalaxy',
};

/** Бренды без глифа: фирменная плитка с инициалами (цвет бренда + короткая метка). */
const BRAND_TILES: Record<string, string> = {
  handbrake: '1B7DAA',
  directx: '2563EB',
  yandexbrowser: 'FC3F1D',
  winrar: 'E44E26',
  nanazip: '4D6BFE',
  aimp: 'FF7A00',
  winscp: '2E8B57',
  everything: 'F59E0B',
  rufus: '2B6CB0',
  hwinfo: 'E53935',
  cpuz: '8E24AA',
  gpuz: '00897B',
  crystaldiskinfo: '1976D2',
  crystaldiskmark: '00838F',
  xnview: '1976D2',
  yandexmusic: 'FFCC00',
  peazip: '607D8B',
  fdm: '009688',
  hwmonitor: 'E53935',
  openal: '455A64',
  slack: '4A154B',
  jdownloader: '1976D2',
  mpchc: '374151',
  potplayer: '7C3AED',
  musicbee: 'F59E0B',
  klite: '0EA5E9',
  shotcut: '2563EB',
  paintdotnet: '2B579A',
  imageglass: '0EA5E9',
  irfanview: '16A34A',
  eaapp: 'D92D20',
  playnite: '6E56CF',
  logitechghub: '00B8FC',
  autoruns: '2563EB',
  processexplorer: '0F766E',
  processmonitor: '0D9488',
  tcpview: '0284C7',
  systeminformer: '4F46E5',
  revouninstaller: '2563EB',
  geekuninstaller: '059669',
  wiztree: '0D9488',
  treesize: '0284C7',
  windirstat: '16A34A',
  ventoy: '2563EB',
  balenaetcher: '0EA5E9',
  ddu: '7C3AED',
  nvcleanstall: '76B900',
  shutup10: '0EA5E9',
  winaero: '6366F1',
  winmerge: '0F766E',
  windowsterminal: '2563EB',
  powershell: '2563EB',
  visualstudio: '68217A',
  npcap: '334155',
  sysinternals: '2563EB',
  adwcleaner: '0EA5E9',
  veracrypt: '2563EB',
  simplewall: 'EF4444',
  calibre: '0D9488',
  sumatrapdf: '16A34A',
  pdf24: 'DC2626',
};

const BRAND_TILE_LABELS: Record<string, string> = {
  handbrake: 'HB',
  directx: 'DX',
  yandexbrowser: 'YB',
  winrar: 'WR',
  nanazip: 'NZ',
  aimp: 'AI',
  winscp: 'WS',
  everything: 'EV',
  rufus: 'RU',
  hwinfo: 'HW',
  cpuz: 'CZ',
  gpuz: 'GZ',
  crystaldiskinfo: 'CD',
  crystaldiskmark: 'CM',
  xnview: 'XN',
  yandexmusic: 'YM',
  peazip: 'PZ',
  fdm: 'FD',
  hwmonitor: 'HM',
  openal: 'AL',
  slack: 'SL',
  jdownloader: 'JD',
  mpchc: 'MC',
  potplayer: 'PP',
  musicbee: 'MB',
  klite: 'KL',
  shotcut: 'SC',
  paintdotnet: 'PD',
  imageglass: 'IG',
  irfanview: 'IV',
  eaapp: 'EA',
  playnite: 'PL',
  logitechghub: 'LG',
  autoruns: 'AR',
  processexplorer: 'PE',
  processmonitor: 'PM',
  tcpview: 'TV',
  systeminformer: 'SI',
  revouninstaller: 'RV',
  geekuninstaller: 'GU',
  wiztree: 'WZ',
  treesize: 'TS',
  windirstat: 'WD',
  ventoy: 'VT',
  balenaetcher: 'BE',
  ddu: 'DD',
  nvcleanstall: 'NC',
  shutup10: 'SU',
  winaero: 'WA',
  winmerge: 'WM',
  windowsterminal: 'WT',
  powershell: 'PS',
  visualstudio: 'VS',
  npcap: 'NP',
  sysinternals: 'SY',
  adwcleaner: 'AW',
  veracrypt: 'VC',
  simplewall: 'SW',
  calibre: 'CB',
  sumatrapdf: 'SP',
  pdf24: 'P2',
};

/** Определение бренда по названию, если в каталоге не заполнено поле icon. */
const NAME_HINTS: Array<[RegExp, string]> = [
  [/visual studio code/i, 'vscode'],
  [/visual c\+\+/i, 'microsoft'],
  [/directx/i, 'directx'],
  [/powertoys/i, 'microsoft'],
  [/handbrake/i, 'handbrake'],
  [/yandex browser/i, 'yandexbrowser'],
  [/winrar/i, 'winrar'],
  [/nanazip/i, 'nanazip'],
  [/\baimp\b/i, 'aimp'],
  [/winscp/i, 'winscp'],
  [/everything/i, 'everything'],
  [/\brufus\b/i, 'rufus'],
  [/hwinfo/i, 'hwinfo'],
  [/cpu-z/i, 'cpuz'],
  [/gpu-z/i, 'gpuz'],
  [/crystaldiskinfo/i, 'crystaldiskinfo'],
  [/crystaldiskmark/i, 'crystaldiskmark'],
  [/\bjava\b/i, 'oracle'],
];

function inferBrandKey(name: string): string {
  return NAME_HINTS.find(([pattern]) => pattern.test(name))?.[1] ?? '';
}

function simpleIconsSlug(raw: string): string | null {
  const match = raw.match(/^https?:\/\/cdn\.simpleicons\.org\/([a-z0-9-]+)(?:\/|$)/i);
  return match ? match[1].toLowerCase() : null;
}

/** Радиус иконки бренда из общей шкалы 8/12/16. */
function brandRadius(size: number): number {
  if (size >= 48) return 16;
  if (size >= 28) return 12;
  return 8;
}

function relativeLuminance(hex: string): number {
  const clean = hex.replace('#', '');
  if (clean.length < 6) return 0;
  const rgb = [0, 2, 4].map((i) => parseInt(clean.slice(i, i + 2), 16) / 255);
  const lin = rgb.map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
}

interface BrandIconProps {
  icon?: string | null;
  name: string;
  size?: number;
}

/**
 * Иконка программы: URL-изображение с сервера, официальный бренд из simple-icons
 * (ключ `brand:<key>` или старое значение без префикса) или аккуратная монограмма.
 */
export function BrandIcon({ icon, name, size = 44 }: BrandIconProps) {
  const raw = (icon ?? '').trim();
  const isUrl = /^https?:\/\//i.test(raw);
  const rawKey = raw.startsWith('brand:') ? raw.slice('brand:'.length) : raw;
  const urlSlug = isUrl ? simpleIconsSlug(raw) : null;
  const candidate = urlSlug || rawKey || inferBrandKey(name);
  const key = candidate ? (BRAND_ALIASES[candidate] ?? candidate) : '';
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  useEffect(() => {
    setFailedUrl(null);
  }, [raw]);

  const glyph = key ? BRANDS[key] : undefined;
  if (glyph) {
    const hex = `#${glyph.hex}`;
    const light = relativeLuminance(glyph.hex) < 0.16;
    return (
      <span
        className="brand-icon"
        aria-hidden="true"
        style={{
          width: size,
          height: size,
          flex: `0 0 ${size}px`,
          borderRadius: brandRadius(size),
          display: 'inline-flex',
          alignItems: 'center',
          justifyContent: 'center',
          background: `color-mix(in srgb, ${hex} 19%, var(--card))`,
          border: `1px solid color-mix(in srgb, ${hex} 30%, transparent)`,
          color: light ? 'var(--text)' : `color-mix(in srgb, ${hex} ${relativeLuminance(glyph.hex) > 0.5 ? 50 : 78}%, var(--text))`,
        }}
      >
        <svg width={Math.round(size * 0.56)} height={Math.round(size * 0.56)} viewBox="0 0 24 24" role="img" aria-label={glyph.title ?? name}>
          <path d={glyph.path} fill="currentColor" />
        </svg>
      </span>
    );
  }

  // Бренд без глифа в simple-icons: та же фирменная плитка, но с инициалами.
  const tileHex = key ? BRAND_TILES[key] : undefined;
  if (tileHex) {
    const hex = `#${tileHex}`;
    const light = relativeLuminance(tileHex) < 0.16;
    return (
      <span
        className="brand-icon"
        aria-hidden="true"
        style={{
          width: size,
          height: size,
          flex: `0 0 ${size}px`,
          borderRadius: brandRadius(size),
          display: 'inline-flex',
          alignItems: 'center',
          justifyContent: 'center',
          background: `color-mix(in srgb, ${hex} 19%, var(--card))`,
          border: `1px solid color-mix(in srgb, ${hex} 30%, transparent)`,
          color: light ? 'var(--text)' : `color-mix(in srgb, ${hex} 72%, var(--text))`,
          fontWeight: 750,
          fontSize: Math.max(12, Math.round(size * 0.34)),
          letterSpacing: '-0.03em',
        }}
      >
        {BRAND_TILE_LABELS[key ?? ''] ?? initials(name)}
      </span>
    );
  }

  // Произвольная картинка (медиа с сервера, CDN): та же плитка, картинка вписана с полями.
  if (isUrl && failedUrl !== raw) {
    const inner = Math.round(size * 0.7);
    return (
      <span
        className="brand-icon"
        aria-hidden="true"
        style={{
          width: size,
          height: size,
          flex: `0 0 ${size}px`,
          borderRadius: brandRadius(size),
          display: 'inline-flex',
          alignItems: 'center',
          justifyContent: 'center',
          overflow: 'hidden',
          background: 'linear-gradient(145deg, var(--card-2), var(--card))',
          border: '1px solid var(--border-strong)',
        }}
      >
        <img
          src={raw}
          alt=""
          aria-hidden="true"
          draggable={false}
          onError={() => setFailedUrl(raw)}
          style={{
            width: inner,
            height: inner,
            borderRadius: brandRadius(inner),
            objectFit: 'contain',
            display: 'block',
          }}
        />
      </span>
    );
  }
  const hue = hashHue(key || name);
  const hue2 = (hue + 34) % 360;
  return (
    <span
      className="brand-icon"
      aria-hidden="true"
      style={{
        width: size,
        height: size,
        flex: `0 0 ${size}px`,
        borderRadius: brandRadius(size),
        display: 'inline-flex',
        alignItems: 'center',
        justifyContent: 'center',
        background: `linear-gradient(145deg, hsl(${hue} 48% 27%), hsl(${hue2} 52% 18%))`,
        border: '1px solid rgba(255,255,255,0.1)',
        color: '#fff',
        fontWeight: 750,
        fontSize: Math.max(12, Math.round(size * 0.34)),
        letterSpacing: '-0.03em',
      }}
    >
      {initials(name)}
    </span>
  );
}

/** Логотип приложения: переработанная иконка UTILHELP (UH на графитовой плитке). */
export function BrandMark({ size = 24 }: { size?: number }) {
  return (
    <img
      className="brand-mark-img"
      src={appIcon}
      width={size}
      height={size}
      alt=""
      aria-hidden="true"
      draggable={false}
      style={{
        width: size,
        height: size,
        flex: `0 0 ${size}px`,
        display: 'block',
        borderRadius: brandRadius(size),
      }}
    />
  );
}
