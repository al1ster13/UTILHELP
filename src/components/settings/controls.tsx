import { useEffect, useRef, useState } from 'react';

export function Toggle({ on, onChange, label }: { on: boolean; onChange: (value: boolean) => void; label: string }) {
  return (
    <button type="button" className={`toggle ${on ? 'on' : ''}`} role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)}>
      <span className="knob" />
    </button>
  );
}

export function NumberInput({ value, min, max, onCommit, label }: { value: number; min: number; max: number; onCommit: (value: number) => void; label: string }) {
  const [draft, setDraft] = useState(String(value));
  useEffect(() => setDraft(String(value)), [value]);
  const commit = () => {
    const n = Number(draft);
    if (Number.isFinite(n)) {
      const clamped = Math.max(min, Math.min(max, Math.round(n)));
      setDraft(String(clamped));
      if (clamped !== value) onCommit(clamped);
    } else {
      setDraft(String(value));
    }
  };
  return (
    <input
      className="input input-sm"
      style={{ width: 96 }}
      type="number"
      min={min}
      max={max}
      value={draft}
      aria-label={label}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); }}
    />
  );
}

export function TextSetting({
  value,
  onCommit,
  onDraftChange,
  placeholder,
  label,
}: {
  value: string;
  onCommit: (value: string) => void;
  onDraftChange?: (value: string) => void;
  placeholder?: string;
  label: string;
}) {
  const [draft, setDraft] = useState(value);
  const inputRef = useRef<HTMLInputElement>(null);
  // Не перезаписываем текст, пока пользователь печатает: поздний ответ saveSettings не должен стирать ввод.
  useEffect(() => {
    if (document.activeElement !== inputRef.current) setDraft(value);
    onDraftChange?.(document.activeElement === inputRef.current ? '' : value);
    // onDraftChange намеренно не в зависимостях: родитель может передать новую ссылку коллбека на каждом рендере.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);
  return (
    <input
      ref={inputRef}
      className="input input-sm"
      value={draft}
      placeholder={placeholder}
      aria-label={label}
      spellCheck={false}
      onChange={(e) => {
        setDraft(e.target.value);
        onDraftChange?.(e.target.value);
      }}
      onBlur={() => {
        if (draft.trim() !== value.trim()) onCommit(draft.trim());
        onDraftChange?.(draft);
      }}
      onKeyDown={(e) => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); }}
    />
  );
}
