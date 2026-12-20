import type { AppSettings } from './types';

export type ThemeAppearance = 'dark' | 'light';

export interface ThemePalette {
  id: string;
  name: { ru: string; en: string };
  description: { ru: string; en: string };
  appearance: ThemeAppearance;
  /** Цвета для миниатюры в каталоге тем. */
  preview: { bg: string; panel: string; card: string; accent: string; text: string; muted: string };
  /** CSS-переменные, которые применяются к :root при выборе темы. */
  tokens: Record<string, string>;
}

export const DEFAULT_DARK_THEME = 'graphite';
export const DEFAULT_LIGHT_THEME = 'daylight';

type SemanticOverrides = Partial<Record<
  '--success' | '--success-soft' | '--warning' | '--warning-soft' | '--danger' | '--danger-soft' | '--info' | '--info-soft',
  string
>>;

// Базовые семантические цвета подобраны так, чтобы текст на card/card-2 и на мягких подложках давал не менее 4.5:1.
const DARK_SEMANTIC: Record<string, string> = {
  '--success': '#3ecf8e',
  '--success-soft': 'rgba(62, 207, 142, 0.13)',
  '--warning': '#f2b84b',
  '--warning-soft': 'rgba(242, 184, 75, 0.14)',
  '--danger': '#ff8e8e',
  '--danger-soft': 'rgba(255, 93, 93, 0.13)',
  '--info': '#7bb7ff',
  '--info-soft': 'rgba(98, 168, 255, 0.13)',
};

const LIGHT_SEMANTIC: Record<string, string> = {
  '--success': '#106b44',
  '--success-soft': 'rgba(16, 107, 68, 0.11)',
  '--warning': '#825307',
  '--warning-soft': 'rgba(130, 83, 7, 0.12)',
  '--danger': '#af2c32',
  '--danger-soft': 'rgba(175, 44, 50, 0.10)',
  '--info': '#1a5dae',
  '--info-soft': 'rgba(26, 93, 174, 0.10)',
};

// Тёмные палитры с более светлыми поверхностями (океан и Nord) требуют более светлых семантических оттенков.
const OCEAN_SEMANTIC: SemanticOverrides = {
  '--success': '#6edbaa',
  '--warning': '#f3c05f',
  '--danger': '#ffa0a0',
  '--info': '#98c8ff',
};

const NORD_SEMANTIC: SemanticOverrides = {
  '--success': '#6edbaa',
  '--warning': '#f4c368',
  '--danger': '#ffa6a6',
  '--info': '#9ac8ff',
};

function semanticTokens(appearance: ThemeAppearance, overrides?: SemanticOverrides): Record<string, string> {
  const base = appearance === 'light' ? LIGHT_SEMANTIC : DARK_SEMANTIC;
  return { ...base, ...(overrides ?? {}) };
}

function darkTokens(
  accent: string,
  accentStrong: string,
  accentSoft: string,
  accentBorder: string,
  accentText: string,
  bg: string,
  bgTranslucent: string,
  panel: string,
  panelTranslucent: string,
  card: string,
  cardHover: string,
  card2: string,
  border: string,
  borderStrong: string,
  text: string,
  text2: string,
  text3: string,
  borderInput: string,
  semanticOverrides?: SemanticOverrides,
): Record<string, string> {
  return {
    '--accent': accent,
    '--accent-strong': accentStrong,
    '--accent-soft': accentSoft,
    '--accent-border': accentBorder,
    '--accent-text': accentText,
    '--accent-gradient': 'linear-gradient(145deg, var(--accent-strong), var(--accent))',
    '--hero-from': cardHover,
    '--hero-to': panel,
    '--bg': bg,
    '--bg-translucent': bgTranslucent,
    '--panel': panel,
    '--panel-translucent': panelTranslucent,
    '--card': card,
    '--card-hover': cardHover,
    '--card-2': card2,
    '--border': border,
    '--border-strong': borderStrong,
    // Граница полей ввода: не менее 3:1 к card/bg/panel (WCAG 1.4.11).
    '--border-input': borderInput,
    '--text': text,
    '--text-2': text2,
    '--text-3': text3,
    '--shadow': '0 18px 50px rgba(0, 0, 0, 0.45)',
    ...semanticTokens('dark', semanticOverrides),
  };
}

function lightTokens(
  accent: string,
  accentStrong: string,
  accentSoft: string,
  accentBorder: string,
  bg: string,
  bgTranslucent: string,
  panel: string,
  panelTranslucent: string,
  card: string,
  cardHover: string,
  card2: string,
  border: string,
  borderStrong: string,
  text: string,
  text2: string,
  text3: string,
  borderInput: string,
): Record<string, string> {
  return {
    '--accent': accent,
    '--accent-strong': accentStrong,
    '--accent-soft': accentSoft,
    '--accent-border': accentBorder,
    '--accent-text': '#ffffff',
    '--accent-gradient': 'linear-gradient(145deg, var(--accent-strong), var(--accent))',
    '--hero-from': panel,
    '--hero-to': card2,
    '--bg': bg,
    '--bg-translucent': bgTranslucent,
    '--panel': panel,
    '--panel-translucent': panelTranslucent,
    '--card': card,
    '--card-hover': cardHover,
    '--card-2': card2,
    '--border': border,
    '--border-strong': borderStrong,
    '--border-input': borderInput,
    '--text': text,
    '--text-2': text2,
    '--text-3': text3,
    '--shadow': '0 18px 50px rgba(30, 41, 59, 0.16)',
    ...semanticTokens('light'),
  };
}

export const THEME_PALETTES: ThemePalette[] = [
  {
    id: 'graphite',
    name: { ru: 'Графит', en: 'Graphite' },
    description: { ru: 'Фирменный тёмный графит с оранжевым rustyfiles', en: 'Signature graphite with rustyfiles orange' },
    appearance: 'dark',
    preview: { bg: '#111214', panel: '#18191c', card: '#1f2126', accent: '#ff772f', text: '#f4f5f7', muted: '#8c919c' },
    tokens: darkTokens(
      '#ff772f', '#ff853f', 'rgba(255, 119, 47, 0.12)', 'rgba(255, 119, 47, 0.42)', '#1b0e05',
      '#111214', 'rgba(17, 18, 20, 0.86)', '#18191c', 'rgba(24, 25, 28, 0.78)', '#1f2126', '#24272d', '#262930',
      'rgba(255, 255, 255, 0.08)', 'rgba(255, 255, 255, 0.15)', '#f4f5f7', '#a2a7b2', '#8c919c', '#6c6d71',
    ),
  },
  {
    id: 'midnight',
    name: { ru: 'Полночь', en: 'Midnight' },
    description: { ru: 'Глубокий синий с холодным электрическим акцентом', en: 'Deep navy with an electric blue accent' },
    appearance: 'dark',
    preview: { bg: '#0c111d', panel: '#111a2b', card: '#16223a', accent: '#79b4ff', text: '#f0f4fb', muted: '#8e9cb4' },
    tokens: darkTokens(
      '#79b4ff', '#8cc0ff', 'rgba(121, 180, 255, 0.12)', 'rgba(121, 180, 255, 0.42)', '#06111f',
      '#0c111d', 'rgba(12, 17, 29, 0.86)', '#111a2b', 'rgba(17, 26, 43, 0.8)', '#16223a', '#1c2b47', '#213354',
      'rgba(160, 190, 255, 0.10)', 'rgba(160, 190, 255, 0.20)', '#f0f4fb', '#9eb0cc', '#8e9cb4', '#646e7f',
    ),
  },
  {
    id: 'emerald',
    name: { ru: 'Изумруд', en: 'Emerald' },
    description: { ru: 'Тёмная зелень и мягкий мятный акцент', en: 'Dark forest tones with a soft mint accent' },
    appearance: 'dark',
    preview: { bg: '#0b1311', panel: '#101d19', card: '#152822', accent: '#3ddc97', text: '#eff8f4', muted: '#92a69e' },
    tokens: darkTokens(
      '#3ddc97', '#63e8ad', 'rgba(61, 220, 151, 0.14)', 'rgba(61, 220, 151, 0.42)', '#04180f',
      '#0b1311', 'rgba(11, 19, 17, 0.86)', '#101d19', 'rgba(16, 29, 25, 0.8)', '#152822', '#1b332b', '#213d34',
      'rgba(160, 255, 220, 0.09)', 'rgba(160, 255, 220, 0.18)', '#eff8f4', '#9bb8ad', '#92a69e', '#63736e',
    ),
  },
  {
    id: 'violet',
    name: { ru: 'Фиалка', en: 'Violet' },
    description: { ru: 'Тёмный индиго с лавандовым свечением', en: 'Dark indigo with a lavender glow' },
    appearance: 'dark',
    preview: { bg: '#100d1a', panel: '#171326', card: '#201a33', accent: '#b39bfb', text: '#f5f2ff', muted: '#9992af' },
    tokens: darkTokens(
      '#b39bfb', '#c6b4ff', 'rgba(179, 155, 251, 0.12)', 'rgba(179, 155, 251, 0.42)', '#150b2e',
      '#100d1a', 'rgba(16, 13, 26, 0.86)', '#171326', 'rgba(23, 19, 38, 0.8)', '#201a33', '#282142', '#30284f',
      'rgba(210, 190, 255, 0.10)', 'rgba(210, 190, 255, 0.20)', '#f5f2ff', '#aca3c7', '#9992af', '#6d687c',
    ),
  },
  {
    id: 'crimson',
    name: { ru: 'Кармин', en: 'Crimson' },
    description: { ru: 'Тёплый уголь и выразительный красный акцент', en: 'Warm charcoal with a bold red accent' },
    appearance: 'dark',
    preview: { bg: '#140f11', panel: '#1e1619', card: '#2a1e22', accent: '#ff8691', text: '#fdf3f4', muted: '#a99598' },
    tokens: darkTokens(
      '#ff8691', '#ff9aa4', 'rgba(255, 134, 145, 0.12)', 'rgba(255, 134, 145, 0.42)', '#26060a',
      '#140f11', 'rgba(20, 15, 17, 0.86)', '#1e1619', 'rgba(30, 22, 25, 0.8)', '#2a1e22', '#34262b', '#3d2d33',
      'rgba(255, 200, 210, 0.09)', 'rgba(255, 200, 210, 0.18)', '#fdf3f4', '#c2a6aa', '#a99598', '#766b6e',
    ),
  },
  {
    id: 'amber',
    name: { ru: 'Янтарь', en: 'Amber' },
    description: { ru: 'Эспрессо и тёплое золото для вечерней работы', en: 'Espresso and warm gold for late sessions' },
    appearance: 'dark',
    preview: { bg: '#14110c', panel: '#1e1912', card: '#2a2319', accent: '#f6b73c', text: '#fbf6ec', muted: '#a99f90' },
    tokens: darkTokens(
      '#f6b73c', '#ffca63', 'rgba(246, 183, 60, 0.14)', 'rgba(246, 183, 60, 0.42)', '#241604',
      '#14110c', 'rgba(20, 17, 12, 0.86)', '#1e1912', 'rgba(30, 25, 18, 0.8)', '#2a2319', '#342c20', '#3f3527',
      'rgba(255, 230, 190, 0.09)', 'rgba(255, 230, 190, 0.18)', '#fbf6ec', '#bfb19a', '#a99f90', '#756f65',
    ),
  },
  {
    id: 'ocean',
    name: { ru: 'Океан', en: 'Ocean' },
    description: { ru: 'Глубокий бирюзовый с ярким циановым акцентом', en: 'Deep teal with a vivid cyan accent' },
    appearance: 'dark',
    preview: { bg: '#0a1317', panel: '#0f1f26', card: '#15303a', accent: '#57dded', text: '#effbfd', muted: '#a2b5ba' },
    tokens: darkTokens(
      '#57dded', '#6ee8f5', 'rgba(87, 221, 237, 0.12)', 'rgba(87, 221, 237, 0.42)', '#04191d',
      '#0a1317', 'rgba(10, 19, 23, 0.86)', '#0f1f26', 'rgba(15, 31, 38, 0.8)', '#15303a', '#1b3c48', '#214956',
      'rgba(170, 240, 250, 0.09)', 'rgba(170, 240, 250, 0.18)', '#effbfd', '#98b8c0', '#a2b5ba', '#667b82',
      OCEAN_SEMANTIC,
    ),
  },
  {
    id: 'nord',
    name: { ru: 'Норд', en: 'Nord' },
    description: { ru: 'Скандинавский полярный графит и ледяной синий', en: 'Scandinavian polar graphite and frost blue' },
    appearance: 'dark',
    preview: { bg: '#1d2129', panel: '#252a34', card: '#2f3542', accent: '#a8d8e4', text: '#eceff4', muted: '#adb4c1' },
    tokens: darkTokens(
      '#a8d8e4', '#b8e0ea', 'rgba(168, 216, 228, 0.12)', 'rgba(168, 216, 228, 0.45)', '#0b1419',
      '#1d2129', 'rgba(29, 33, 41, 0.88)', '#252a34', 'rgba(37, 42, 52, 0.84)', '#2f3542', '#363d4b', '#3d4555',
      'rgba(216, 222, 233, 0.12)', 'rgba(216, 222, 233, 0.22)', '#eceff4', '#b8c0cf', '#adb4c1', '#7b7f89',
      NORD_SEMANTIC,
    ),
  },
  {
    id: 'daylight',
    name: { ru: 'Дневной свет', en: 'Daylight' },
    description: { ru: 'Чистый светлый интерфейс с оранжевым акцентом', en: 'Clean light interface with an orange accent' },
    appearance: 'light',
    preview: { bg: '#eef0f4', panel: '#ffffff', card: '#ffffff', accent: '#ae4108', text: '#15181e', muted: '#666c76' },
    tokens: lightTokens(
      '#ae4108', '#c84e0f', 'rgba(174, 65, 8, 0.08)', 'rgba(174, 65, 8, 0.42)',
      '#eef0f4', 'rgba(244, 246, 249, 0.84)', '#ffffff', 'rgba(255, 255, 255, 0.8)', '#ffffff', '#f7f8fb', '#eef1f6',
      'rgba(17, 24, 39, 0.09)', 'rgba(17, 24, 39, 0.17)', '#15181e', '#58606e', '#666c76', '#88898c',
    ),
  },
  {
    id: 'paper',
    name: { ru: 'Бумага', en: 'Paper' },
    description: { ru: 'Тёплая слоновая кость и терракотовый акцент', en: 'Warm ivory and a terracotta accent' },
    appearance: 'light',
    preview: { bg: '#f3eee5', panel: '#fbf8f2', card: '#fffdf9', accent: '#9e4114', text: '#2a231b', muted: '#706557' },
    tokens: lightTokens(
      '#9e4114', '#bf5622', 'rgba(158, 65, 20, 0.11)', 'rgba(158, 65, 20, 0.42)',
      '#f3eee5', 'rgba(246, 242, 234, 0.86)', '#fbf8f2', 'rgba(251, 248, 242, 0.84)', '#fffdf9', '#f8f3ea', '#eee6d9',
      'rgba(70, 50, 25, 0.11)', 'rgba(70, 50, 25, 0.20)', '#2a231b', '#6b5d4c', '#706557', '#8c8781',
    ),
  },
  {
    id: 'mint',
    name: { ru: 'Мята', en: 'Mint' },
    description: { ru: 'Прохладный светлый фон и спокойный зелёный', en: 'Cool light surfaces with a calm green accent' },
    appearance: 'light',
    preview: { bg: '#ebf3ef', panel: '#f8fcf9', card: '#ffffff', accent: '#0c6e4c', text: '#13231c', muted: '#5d6d66' },
    tokens: lightTokens(
      '#0c6e4c', '#0f865b', 'rgba(12, 110, 76, 0.11)', 'rgba(12, 110, 76, 0.42)',
      '#ebf3ef', 'rgba(240, 247, 244, 0.86)', '#f8fcf9', 'rgba(248, 252, 249, 0.84)', '#ffffff', '#f3f9f6', '#e3efe9',
      'rgba(15, 60, 40, 0.10)', 'rgba(15, 60, 40, 0.18)', '#13231c', '#50685e', '#5d6d66', '#828a87',
    ),
  },
  {
    id: 'lavender',
    name: { ru: 'Лаванда', en: 'Lavender' },
    description: { ru: 'Мягкий сиреневый светлый фон и фиолетовый акцент', en: 'Soft lilac light surfaces with a violet accent' },
    appearance: 'light',
    preview: { bg: '#f1eefb', panel: '#fbfaff', card: '#ffffff', accent: '#5b3be0', text: '#1d1830', muted: '#6a657a' },
    tokens: lightTokens(
      '#5b3be0', '#6f50f0', 'rgba(91, 59, 224, 0.10)', 'rgba(91, 59, 224, 0.40)',
      '#f1eefb', 'rgba(246, 244, 253, 0.86)', '#fbfaff', 'rgba(251, 250, 255, 0.84)', '#ffffff', '#f7f5fd', '#ebe6f8',
      'rgba(50, 30, 110, 0.10)', 'rgba(50, 30, 110, 0.18)', '#1d1830', '#5f5878', '#6a657a', '#898793',
    ),
  },
];

export function getPalette(id: string | null | undefined): ThemePalette | undefined {
  if (!id) return undefined;
  return THEME_PALETTES.find((palette) => palette.id === id);
}

export interface ResolvedTheme {
  appearance: ThemeAppearance;
  palette: ThemePalette;
  /** Явно выбрана палитра или это значение по умолчанию для темы. */
  explicit: boolean;
}

/**
 * Определяет итоговую палитру и внешний вид.
 * - system + пустая палитра → тёмная/светлая по Windows;
 * - явная палитра из каталога → её внешний вид;
 * - theme dark/light без палитры → graphite/daylight.
 */
export function resolveTheme(settings: Pick<AppSettings, 'theme' | 'palette'>, systemDark: boolean): ResolvedTheme {
  const selected = getPalette(settings.palette);
  if (selected) {
    return { appearance: selected.appearance, palette: selected, explicit: true };
  }
  let appearance: ThemeAppearance;
  if (settings.theme === 'system') appearance = systemDark ? 'dark' : 'light';
  else appearance = settings.theme === 'light' ? 'light' : 'dark';
  const palette = getPalette(appearance === 'dark' ? DEFAULT_DARK_THEME : DEFAULT_LIGHT_THEME) as ThemePalette;
  return { appearance, palette, explicit: false };
}

/** Применить палитру к корневому элементу: data-атрибуты + CSS-переменные. */
export function applyThemeToDocument(resolved: ResolvedTheme, reduceMotion: boolean, lang: string) {
  const root = document.documentElement;
  root.dataset.theme = resolved.appearance;
  root.dataset.palette = resolved.palette.id;
  root.dataset.reduceMotion = String(reduceMotion);
  root.lang = lang;
  for (const [name, value] of Object.entries(resolved.palette.tokens)) {
    root.style.setProperty(name, value);
  }
}
