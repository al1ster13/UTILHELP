import type { AppSettings, WindowBackdrop } from './types';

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

export const DEFAULT_DARK_THEME = 'obsidian';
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
    id: 'rose',
    name: { ru: 'Роза', en: 'Rose' },
    description: { ru: 'Пыльная слива и нежно-розовый акцент', en: 'Muted plum surfaces with a soft rose accent' },
    appearance: 'dark',
    preview: { bg: '#130e11', panel: '#1d151a', card: '#291d24', accent: '#ff85b3', text: '#fdf2f6', muted: '#ab96a0' },
    tokens: darkTokens(
      '#ff85b3', '#ff9cc4', 'rgba(255, 133, 179, 0.12)', 'rgba(255, 133, 179, 0.42)', '#260614',
      '#130e11', 'rgba(19, 14, 17, 0.86)', '#1d151a', 'rgba(29, 21, 26, 0.8)', '#291d24', '#30222b', '#352730',
      'rgba(255, 190, 220, 0.09)', 'rgba(255, 190, 220, 0.18)', '#fdf2f6', '#c4aab5', '#ab96a0', '#7c6b73',
    ),
  },
  {
    id: 'obsidian',
    name: { ru: 'Обсидиан', en: 'Obsidian' },
    description: { ru: 'Глубокий чёрный и монохромный серебристый акцент', en: 'Pitch-black surfaces with a monochrome silver accent' },
    appearance: 'dark',
    preview: { bg: '#060608', panel: '#0e0e11', card: '#16161a', accent: '#e4e4e7', text: '#fafafa', muted: '#9c9ca8' },
    tokens: darkTokens(
      '#e4e4e7', '#f4f4f5', 'rgba(228, 228, 231, 0.12)', 'rgba(228, 228, 231, 0.42)', '#111113',
      '#060608', 'rgba(6, 6, 8, 0.88)', '#0e0e11', 'rgba(14, 14, 17, 0.82)', '#16161a', '#1e1e24', '#26262e',
      'rgba(255, 255, 255, 0.08)', 'rgba(255, 255, 255, 0.16)', '#fafafa', '#b4b4be', '#9c9ca8', '#70707a',
    ),
  },
  {
    id: 'cyberpunk',
    name: { ru: 'Киберпанк', en: 'Cyberpunk' },
    description: { ru: 'Неоново-жёлтый акцент на угольном асфальте', en: 'Neon yellow accent on asphalt charcoal' },
    appearance: 'dark',
    preview: { bg: '#0b0c10', panel: '#13151c', card: '#1c1f29', accent: '#fcee0a', text: '#f7f7f2', muted: '#9ba0b5' },
    tokens: darkTokens(
      '#fcee0a', '#fff43d', 'rgba(252, 238, 10, 0.12)', 'rgba(252, 238, 10, 0.42)', '#171600',
      '#0b0c10', 'rgba(11, 12, 16, 0.86)', '#13151c', 'rgba(19, 21, 28, 0.8)', '#1c1f29', '#262a37', '#303546',
      'rgba(252, 238, 10, 0.08)', 'rgba(252, 238, 10, 0.20)', '#f7f7f2', '#b8bccf', '#9ba0b5', '#6c7182',
    ),
  },
  {
    id: 'catppuccin',
    name: { ru: 'Капучино (Mocha)', en: 'Catppuccin Mocha' },
    description: { ru: 'Пастельный мокко с лавандово-сливовым акцентом', en: 'Pastel mocha base with a lavender-mauve accent' },
    appearance: 'dark',
    preview: { bg: '#11111b', panel: '#181825', card: '#1e1e2e', accent: '#cba6f7', text: '#cdd6f4', muted: '#9aa0b8' },
    tokens: darkTokens(
      '#cba6f7', '#d8bcff', 'rgba(203, 166, 247, 0.12)', 'rgba(203, 166, 247, 0.42)', '#1e1030',
      '#11111b', 'rgba(17, 17, 27, 0.86)', '#181825', 'rgba(24, 24, 37, 0.8)', '#1e1e2e', '#252536', '#2b2b3f',
      'rgba(205, 214, 244, 0.09)', 'rgba(205, 214, 244, 0.18)', '#cdd6f4', '#a6adc8', '#9aa0b8', '#787b92',
    ),
  },
  {
    id: 'tokyo-night',
    name: { ru: 'Токио Найт', en: 'Tokyo Night' },
    description: { ru: 'Ночной синий мегаполис и мягкий лунный свет', en: 'Night-city blue with soft moonlit highlights' },
    appearance: 'dark',
    preview: { bg: '#16161e', panel: '#1a1b26', card: '#1f2130', accent: '#8fb8ff', text: '#d5d9f2', muted: '#a1a8c4' },
    tokens: darkTokens(
      '#8fb8ff', '#a3c5ff', 'rgba(143, 184, 255, 0.12)', 'rgba(143, 184, 255, 0.42)', '#0c1426',
      '#16161e', 'rgba(22, 22, 30, 0.86)', '#1a1b26', 'rgba(26, 27, 38, 0.8)', '#1f2130', '#252839', '#292c3f',
      'rgba(170, 195, 255, 0.10)', 'rgba(170, 195, 255, 0.20)', '#d5d9f2', '#a9b1d6', '#a1a8c4', '#767d96',
    ),
  },
  {
    id: 'dracula',
    name: { ru: 'Дракула', en: 'Dracula' },
    description: { ru: 'Классическая тёмная гамма с фиолетовым и сиреневым', en: 'Classic dark palette with violet and lilac accents' },
    appearance: 'dark',
    preview: { bg: '#1e1f29', panel: '#262834', card: '#2b2d3a', accent: '#d1b3f7', text: '#f8f8f2', muted: '#b8bbcd' },
    tokens: darkTokens(
      '#d1b3f7', '#dcc4fa', 'rgba(209, 179, 247, 0.12)', 'rgba(209, 179, 247, 0.42)', '#1b1029',
      '#1e1f29', 'rgba(30, 31, 41, 0.86)', '#262834', 'rgba(38, 40, 52, 0.8)', '#2b2d3a', '#313442', '#363947',
      'rgba(220, 210, 255, 0.10)', 'rgba(220, 210, 255, 0.20)', '#f8f8f2', '#d0d2e0', '#b8bbcd', '#8c91a3',
      { '--danger': '#ffa3a3', '--info': '#8cc8ff' },
    ),
  },
  {
    id: 'gruvbox',
    name: { ru: 'Gruvbox', en: 'Gruvbox' },
    description: { ru: 'Ретро-палитра: тёплая охра, кремовый текст и золото', en: 'Retro palette: warm ochre, cream text and gold' },
    appearance: 'dark',
    preview: { bg: '#1d2021', panel: '#282828', card: '#2f2e2c', accent: '#fabd2f', text: '#fbf1c7', muted: '#c4b595' },
    tokens: darkTokens(
      '#fabd2f', '#ffcc5c', 'rgba(250, 189, 47, 0.12)', 'rgba(250, 189, 47, 0.42)', '#241703',
      '#1d2021', 'rgba(29, 32, 33, 0.88)', '#282828', 'rgba(40, 40, 40, 0.84)', '#2f2e2c', '#353330', '#3a3834',
      'rgba(251, 241, 199, 0.10)', 'rgba(251, 241, 199, 0.20)', '#fbf1c7', '#d5c4a1', '#c4b595', '#958877',
    ),
  },
  {
    id: 'monokai',
    name: { ru: 'Monokai', en: 'Monokai' },
    description: { ru: 'Терпкий графит редактора и лаймовый акцент', en: 'Tangy editor charcoal with a lime accent' },
    appearance: 'dark',
    preview: { bg: '#1e1f1c', panel: '#272822', card: '#2c2d27', accent: '#a6e22e', text: '#f8f8f2', muted: '#b8b9ad' },
    tokens: darkTokens(
      '#a6e22e', '#b8ef54', 'rgba(166, 226, 46, 0.12)', 'rgba(166, 226, 46, 0.42)', '#141f02',
      '#1e1f1c', 'rgba(30, 31, 28, 0.88)', '#272822', 'rgba(39, 40, 34, 0.84)', '#2c2d27', '#32332d', '#383933',
      'rgba(248, 248, 242, 0.10)', 'rgba(248, 248, 242, 0.20)', '#f8f8f2', '#d2d2c6', '#b8b9ad', '#898b80',
    ),
  },
  {
    id: 'solarized-dark',
    name: { ru: 'Solarized Тёмный', en: 'Solarized Dark' },
    description: { ru: 'Точные оттенки Solarized: глубокий teal и бирюзовый', en: 'Exact Solarized tones: deep teal and turquoise' },
    appearance: 'dark',
    preview: { bg: '#002b36', panel: '#06303b', card: '#073641', accent: '#5fd3bc', text: '#eee8d5', muted: '#c0d2c5' },
    tokens: darkTokens(
      '#5fd3bc', '#7be0cc', 'rgba(95, 211, 188, 0.12)', 'rgba(95, 211, 188, 0.42)', '#03211d',
      '#002b36', 'rgba(0, 43, 54, 0.88)', '#06303b', 'rgba(6, 48, 59, 0.84)', '#073641', '#073944', '#0b434e',
      'rgba(238, 232, 213, 0.12)', 'rgba(238, 232, 213, 0.22)', '#eee8d5', '#d2dccd', '#c0d2c5', '#7baab0',
      { '--success': '#6ee6aa', '--warning': '#f5c264', '--danger': '#ffa6a6', '--info': '#93cbff' },
    ),
  },
  {
    id: 'synthwave',
    name: { ru: 'Синтвейв', en: 'Synthwave' },
    description: { ru: 'Ретро-волна 80-х: пурпурная тьма и неоновый циан', en: '80s retro wave: purple night and neon cyan' },
    appearance: 'dark',
    preview: { bg: '#100c1d', panel: '#191331', card: '#211a3c', accent: '#38e8ff', text: '#f4f1ff', muted: '#b4aae0' },
    tokens: darkTokens(
      '#38e8ff', '#62f0ff', 'rgba(56, 232, 255, 0.12)', 'rgba(56, 232, 255, 0.42)', '#032025',
      '#100c1d', 'rgba(16, 12, 29, 0.86)', '#191331', 'rgba(25, 19, 49, 0.8)', '#211a3c', '#272047', '#2d254f',
      'rgba(170, 150, 255, 0.10)', 'rgba(170, 150, 255, 0.20)', '#f4f1ff', '#beb4e8', '#b4aae0', '#857ba8',
    ),
  },
  {
    id: 'aurora',
    name: { ru: 'Аврора', en: 'Aurora' },
    description: { ru: 'Полярное сияние: холодная ночь и мятно-зелёный свет', en: 'Northern lights: cold night and mint green glow' },
    appearance: 'dark',
    preview: { bg: '#0b1218', panel: '#111d24', card: '#16262d', accent: '#6ee7b7', text: '#eef7f5', muted: '#a5bdb8' },
    tokens: darkTokens(
      '#6ee7b7', '#8ff0c9', 'rgba(110, 231, 183, 0.12)', 'rgba(110, 231, 183, 0.42)', '#052318',
      '#0b1218', 'rgba(11, 18, 24, 0.86)', '#111d24', 'rgba(17, 29, 36, 0.8)', '#16262d', '#1b2d36', '#20333d',
      'rgba(150, 240, 210, 0.09)', 'rgba(150, 240, 210, 0.18)', '#eef7f5', '#b5cdc8', '#a5bdb8', '#7c9496',
    ),
  },
  {
    id: 'espresso',
    name: { ru: 'Эспрессо', en: 'Espresso' },
    description: { ru: 'Тёмный кофе, карамель и кремовый текст', en: 'Dark coffee, caramel and cream text' },
    appearance: 'dark',
    preview: { bg: '#120d0a', panel: '#1c1510', card: '#281e17', accent: '#e6b88a', text: '#faf3ea', muted: '#b09d8b' },
    tokens: darkTokens(
      '#e6b88a', '#f0caa3', 'rgba(230, 184, 138, 0.12)', 'rgba(230, 184, 138, 0.42)', '#261505',
      '#120d0a', 'rgba(18, 13, 10, 0.86)', '#1c1510', 'rgba(28, 21, 16, 0.8)', '#281e17', '#32261d', '#3b2d23',
      'rgba(240, 210, 180, 0.09)', 'rgba(240, 210, 180, 0.18)', '#faf3ea', '#cbb8a5', '#b8a490', '#857364',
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
  {
    id: 'rosewater',
    name: { ru: 'Розовая вода', en: 'Rosewater' },
    description: { ru: 'Нежно-розовый светлый фон и ягодный акцент', en: 'Soft blush light surfaces with a berry accent' },
    appearance: 'light',
    preview: { bg: '#faf0f3', panel: '#fff8fa', card: '#ffffff', accent: '#9e2146', text: '#2d141d', muted: '#735e67' },
    tokens: lightTokens(
      '#9e2146', '#b62c56', 'rgba(158, 33, 70, 0.10)', 'rgba(158, 33, 70, 0.40)',
      '#faf0f3', 'rgba(252, 245, 247, 0.86)', '#fff8fa', 'rgba(255, 248, 250, 0.84)', '#ffffff', '#fcf3f6', '#f3e3e9',
      'rgba(110, 40, 65, 0.10)', 'rgba(110, 40, 65, 0.18)', '#2d141d', '#634b56', '#735e67', '#928086',
    ),
  },
  {
    id: 'sky',
    name: { ru: 'Небо', en: 'Sky' },
    description: { ru: 'Воздушный голубой фон и насыщенный синий', en: 'Airy sky-blue background with a rich blue accent' },
    appearance: 'light',
    preview: { bg: '#eef5fd', panel: '#f8fbff', card: '#ffffff', accent: '#1458ab', text: '#0f2238', muted: '#4d657d' },
    tokens: lightTokens(
      '#1458ab', '#1764b8', 'rgba(20, 88, 171, 0.10)', 'rgba(20, 88, 171, 0.40)',
      '#eef5fd', 'rgba(242, 248, 254, 0.86)', '#f8fbff', 'rgba(248, 251, 255, 0.84)', '#ffffff', '#f3f8fe', '#e2eefb',
      'rgba(20, 80, 160, 0.10)', 'rgba(20, 80, 160, 0.18)', '#0f2238', '#3e5873', '#4d657d', '#74899d',
    ),
  },
  {
    id: 'sage',
    name: { ru: 'Шалфей', en: 'Sage' },
    description: { ru: 'Приглушённая зелень листьев на светлом фоне', en: 'Muted sage-leaf green on light surfaces' },
    appearance: 'light',
    preview: { bg: '#eff4ee', panel: '#f8fbf7', card: '#ffffff', accent: '#356b35', text: '#172619', muted: '#566c57' },
    tokens: lightTokens(
      '#356b35', '#448447', 'rgba(53, 107, 53, 0.10)', 'rgba(53, 107, 53, 0.40)',
      '#eff4ee', 'rgba(244, 249, 243, 0.86)', '#f8fbf7', 'rgba(248, 251, 247, 0.84)', '#ffffff', '#f4f8f3', '#e3ede2',
      'rgba(35, 75, 35, 0.10)', 'rgba(35, 75, 35, 0.18)', '#172619', '#475e49', '#566c57', '#7e917e',
    ),
  },
  {
    id: 'sand',
    name: { ru: 'Песок', en: 'Sand' },
    description: { ru: 'Песчаная охра и бронзовый акцент', en: 'Sandy ochre tones with a bronze accent' },
    appearance: 'light',
    preview: { bg: '#f6f2e9', panel: '#fcf9f3', card: '#ffffff', accent: '#7c4e0d', text: '#2b2214', muted: '#6f614b' },
    tokens: lightTokens(
      '#7c4e0d', '#925c14', 'rgba(124, 78, 13, 0.10)', 'rgba(124, 78, 13, 0.40)',
      '#f6f2e9', 'rgba(250, 247, 240, 0.86)', '#fcf9f3', 'rgba(252, 249, 243, 0.84)', '#ffffff', '#faf6ee', '#eee7d8',
      'rgba(90, 65, 25, 0.11)', 'rgba(90, 65, 25, 0.20)', '#2b2214', '#62543d', '#6f614b', '#8d8170',
    ),
  },
  {
    id: 'solarized-light',
    name: { ru: 'Solarized Светлый', en: 'Solarized Light' },
    description: { ru: 'Классический светлый Solarized с кобальтовым акцентом', en: 'Classic Solarized cream tones with a cobalt accent' },
    appearance: 'light',
    preview: { bg: '#fdf6e3', panel: '#fffcf3', card: '#fffef8', accent: '#155ca8', text: '#073642', muted: '#4d6a6e' },
    tokens: {
      ...lightTokens(
        '#155ca8', '#1a6ac2', 'rgba(21, 92, 168, 0.10)', 'rgba(21, 92, 168, 0.40)',
        '#fdf6e3', 'rgba(253, 248, 232, 0.86)', '#fffcf3', 'rgba(255, 252, 243, 0.84)', '#fffef8', '#faf3df', '#eee8d5',
        'rgba(7, 54, 66, 0.11)', 'rgba(7, 54, 66, 0.20)', '#073642', '#3f5c63', '#4d6a6e', '#7a9395',
      ),
      '--warning': '#7a4b06',
      '--danger': '#ad2d2c',
    },
  },
  {
    id: 'sakura',
    name: { ru: 'Сакура', en: 'Sakura' },
    description: { ru: 'Вишнёвый цвет на белом и малиновый акцент', en: 'Cherry-blossom whites with a raspberry accent' },
    appearance: 'light',
    preview: { bg: '#fdf2f6', panel: '#fff8fb', card: '#ffffff', accent: '#a12454', text: '#2f1522', muted: '#785968' },
    tokens: lightTokens(
      '#a12454', '#b62f65', 'rgba(161, 36, 84, 0.10)', 'rgba(161, 36, 84, 0.40)',
      '#fdf2f6', 'rgba(254, 247, 250, 0.86)', '#fff8fb', 'rgba(255, 248, 251, 0.84)', '#ffffff', '#fdf5f9', '#f7e4ee',
      'rgba(120, 30, 70, 0.10)', 'rgba(120, 30, 70, 0.18)', '#2f1522', '#684a59', '#785968', '#947882',
    ),
  },
];

/** Режим фона окна с учётом старых settings.json, где хранился только флаг mica. */
export function resolveBackdrop(settings: Pick<AppSettings, 'mica' | 'backdrop'>): WindowBackdrop {
  const value = settings.backdrop;
  if (value === 'hyperglass') return 'glass';
  if (value === 'none' || value === 'mica' || value === 'mica-alt' || value === 'glass') {
    return value;
  }
  return settings.mica ? 'mica' : 'none';
}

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
 * - theme dark/light без палитры → obsidian/daylight.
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
