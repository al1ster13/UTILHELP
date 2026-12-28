import { afterEach, describe, expect, it, vi } from 'vitest';
import { playChime, resetAudioContextForTests } from './sound';

describe('playChime', () => {
  afterEach(() => {
    resetAudioContextForTests();
    vi.unstubAllGlobals();
  });

  it('без AudioContext и window не бросает ошибок', () => {
    expect(() => playChime(true)).not.toThrow();
    expect(() => playChime(false)).not.toThrow();
  });

  it('переиспользует единый AudioContext между вызовами', () => {
    const osc = {
      type: '',
      frequency: { setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() },
      connect: vi.fn().mockReturnThis(),
      start: vi.fn(),
      stop: vi.fn(),
      disconnect: vi.fn(),
      onended: null as (() => void) | null,
    };
    const ctx = {
      state: 'running',
      currentTime: 0,
      destination: {},
      createOscillator: vi.fn(() => ({ ...osc })),
      createGain: vi.fn(() => ({ gain: { setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() }, connect: vi.fn().mockReturnThis(), disconnect: vi.fn() })),
      resume: vi.fn().mockResolvedValue(undefined),
      close: vi.fn(),
    };
    const ctorSpy = vi.fn();
    class FakeAudioContext {
      constructor() {
        ctorSpy();
        return ctx;
      }
    }
    vi.stubGlobal('window', { AudioContext: FakeAudioContext });

    playChime(true);
    playChime(false);
    expect(ctorSpy).toHaveBeenCalledTimes(1);
    expect(ctx.createOscillator).toHaveBeenCalledTimes(2);
  });
});
