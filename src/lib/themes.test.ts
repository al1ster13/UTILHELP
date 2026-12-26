import { describe, expect, it } from 'vitest';
import { THEME_PALETTES } from './themes';

interface Rgb {
  r: number;
  g: number;
  b: number;
  a: number;
}

function parseColor(raw: string): Rgb {
  const value = raw.trim();
  if (value.startsWith('#')) {
    const hex = value.slice(1);
    const full = hex.length === 3 ? hex.split('').map((ch) => ch + ch).join('') : hex;
    return {
      r: parseInt(full.slice(0, 2), 16),
      g: parseInt(full.slice(2, 4), 16),
      b: parseInt(full.slice(4, 6), 16),
      a: 1,
    };
  }
  const match = value.match(/rgba?\(([^)]+)\)/i);
  if (!match) throw new Error(`Не удалось разобрать цвет: ${raw}`);
  const parts = match[1].split(',').map((part) => Number(part.trim()));
  return { r: parts[0], g: parts[1], b: parts[2], a: parts[3] ?? 1 };
}

function composite(foreground: Rgb, background: Rgb): Rgb {
  const alpha = foreground.a;
  return {
    r: foreground.r * alpha + background.r * (1 - alpha),
    g: foreground.g * alpha + background.g * (1 - alpha),
    b: foreground.b * alpha + background.b * (1 - alpha),
    a: 1,
  };
}

function luminance(color: Rgb): number {
  const channel = (value: number) => {
    const normalized = value / 255;
    return normalized <= 0.03928 ? normalized / 12.92 : ((normalized + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b);
}

function contrast(foreground: Rgb, background: Rgb): number {
  const first = luminance(foreground);
  const second = luminance(background);
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
}

function token(palette: (typeof THEME_PALETTES)[number], name: string): Rgb {
  const value = palette.tokens[name];
  if (!value) throw new Error(`В палитре ${palette.id} нет токена ${name}`);
  return parseColor(value);
}

const SURFACES = ['--bg', '--panel', '--card', '--card-hover', '--card-2'] as const;
const TEXT_TOKENS = ['--text', '--text-2', '--text-3'] as const;
const SEMANTIC_TOKENS = ['--success', '--warning', '--danger', '--info'] as const;

describe('контраст палитр WCAG AA', () => {
  it('содержит 30 палитр: 20 тёмных и 10 светлых с уникальными id', () => {
    expect(THEME_PALETTES).toHaveLength(30);
    expect(THEME_PALETTES.filter((palette) => palette.appearance === 'dark')).toHaveLength(20);
    expect(THEME_PALETTES.filter((palette) => palette.appearance === 'light')).toHaveLength(10);
    expect(new Set(THEME_PALETTES.map((palette) => palette.id)).size).toBe(30);
    expect(THEME_PALETTES[0].id).toBe('obsidian');
  });

  it.each(THEME_PALETTES.map((palette) => [palette.id, palette] as const))(
    '%s: текст, акценты и семантика дают не менее 4.5:1',
    (_id, palette) => {
      const failures: string[] = [];
      const surfaces = SURFACES.map((name) => ({ name, color: token(palette, name) }));

      for (const textToken of TEXT_TOKENS) {
        const foreground = token(palette, textToken);
        for (const surface of surfaces) {
          const ratio = contrast(foreground, surface.color);
          if (ratio < 4.5) failures.push(`${textToken} на ${surface.name}: ${ratio.toFixed(2)}`);
        }
      }

      const accent = token(palette, '--accent');
      const accentSoft = token(palette, '--accent-soft');
      const accentText = token(palette, '--accent-text');
      for (const surface of surfaces) {
        const direct = contrast(accent, surface.color);
        if (direct < 4.5) failures.push(`--accent на ${surface.name}: ${direct.toFixed(2)}`);
        const softRatio = contrast(accent, composite(accentSoft, surface.color));
        if (softRatio < 4.5) failures.push(`--accent на --accent-soft/${surface.name}: ${softRatio.toFixed(2)}`);
      }
      const onAccent = contrast(accentText, accent);
      if (onAccent < 4.5) failures.push(`--accent-text на --accent: ${onAccent.toFixed(2)}`);
      const onAccentStrong = contrast(accentText, token(palette, '--accent-strong'));
      if (onAccentStrong < 4.5) failures.push(`--accent-text на --accent-strong: ${onAccentStrong.toFixed(2)}`);

      for (const semanticToken of SEMANTIC_TOKENS) {
        const foreground = token(palette, semanticToken);
        const soft = token(palette, `${semanticToken}-soft`);
        for (const surface of surfaces) {
          const direct = contrast(foreground, surface.color);
          if (direct < 4.5) failures.push(`${semanticToken} на ${surface.name}: ${direct.toFixed(2)}`);
          const softRatio = contrast(foreground, composite(soft, surface.color));
          if (softRatio < 4.5) failures.push(`${semanticToken} на ${semanticToken}-soft/${surface.name}: ${softRatio.toFixed(2)}`);
        }
      }

      expect(failures).toEqual([]);
    },
  );

  it.each(THEME_PALETTES.map((palette) => [palette.id, palette] as const))(
    '%s: граница полей ввода даёт не менее 3:1 к card, bg и panel',
    (_id, palette) => {
      const border = token(palette, '--border-input');
      for (const surfaceName of ['--card', '--bg', '--panel'] as const) {
        const ratio = contrast(border, token(palette, surfaceName));
        expect(ratio, `${surfaceName}: ${ratio.toFixed(2)}`).toBeGreaterThanOrEqual(3);
      }
    },
  );
});
