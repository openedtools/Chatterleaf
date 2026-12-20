'use client';

// A small menu that opens under its button: arrow keys move, Enter chooses, Escape or a click
// elsewhere closes it and gives focus back to the button.

import { useEffect, useRef, useState, type ReactNode } from 'react';

export type MenuItem = { key: string; label: ReactNode; icon?: ReactNode; current?: boolean; onChoose: () => void };

export function Menu({
  label,
  button,
  items,
  className = 'quiet-button',
  align = 'left',
}: {
  label: string;
  button: ReactNode;
  items: MenuItem[];
  className?: string;
  align?: 'left' | 'right';
}) {
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const first = list.current?.querySelector<HTMLElement>('[aria-checked="true"]') ?? list.current?.querySelector<HTMLElement>('[role^="menuitem"]');
    first?.focus();
    const away = (e: PointerEvent) => {
      if (!list.current?.contains(e.target as Node) && !opener.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener('pointerdown', away);
    return () => window.removeEventListener('pointerdown', away);
  }, [open]);

  const close = () => {
    setOpen(false);
    opener.current?.focus();
  };

  const keys = (e: React.KeyboardEvent) => {
    const all = Array.from(list.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]') ?? []);
    const at = all.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      all[(at + 1) % all.length]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      all[(at - 1 + all.length) % all.length]?.focus();
    } else if (e.key === 'Tab') {
      setOpen(false);
    }
  };

  return (
    <span className="menu-holder">
      <button ref={opener} type="button" className={className} aria-label={label} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        {button}
      </button>
      {open && (
        <div ref={list} className={`menu menu-${align}`} role="menu" aria-label={label} onKeyDown={keys}>
          {items.map((item) => (
            <button
              key={item.key}
              type="button"
              role={item.current === undefined ? 'menuitem' : 'menuitemradio'}
              aria-checked={item.current === undefined ? undefined : item.current}
              tabIndex={-1}
              className="menu-item"
              onClick={() => {
                close();
                item.onChoose();
              }}
            >
              {item.icon}
              <span>{item.label}</span>
            </button>
          ))}
        </div>
      )}
    </span>
  );
}
