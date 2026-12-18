'use client';

import { useState, useEffect, useCallback, useRef } from 'react';
import { Search, X } from 'lucide-react';

interface SearchBarProps {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  debounceMs?: number;
}

export default function SearchBar({
  value,
  onChange,
  placeholder = "Search markets by title or description...",
  debounceMs = 300
}: SearchBarProps) {
  const [localValue, setLocalValue] = useState(value);
  // #1786 — ref so the keyboard shortcut handler can focus the input
  const inputRef = useRef<HTMLInputElement>(null);

  // Debounced search implementation
  useEffect(() => {
    const timer = setTimeout(() => {
      onChange(localValue);
    }, debounceMs);

    return () => clearTimeout(timer);
  }, [localValue, onChange, debounceMs]);

  // Sync with external value changes
  useEffect(() => {
    setLocalValue(value);
  }, [value]);

  const handleClear = useCallback(() => {
    setLocalValue('');
    onChange('');
  }, [onChange]);

  const handleInputChange = useCallback((e: React.ChangeEvent<HTMLInputElement>) => {
    setLocalValue(e.target.value);
  }, []);

  // #1786 — global keyboard shortcuts: "/" to focus, Escape to clear/blur
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      const isTypingElsewhere =
        target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.tagName === 'SELECT' ||
        target.isContentEditable;

      if (e.key === '/' && !isTypingElsewhere) {
        e.preventDefault();
        inputRef.current?.focus();
        return;
      }

      if (e.key === 'Escape' && document.activeElement === inputRef.current) {
        e.preventDefault();
        handleClear();
        inputRef.current?.blur();
      }
    };

    document.addEventListener('keydown', handleKeyDown);
    return () => document.removeEventListener('keydown', handleKeyDown);
  }, [handleClear]);

  return (
    <div className="relative">
      <div className="relative">
        <Search className="absolute left-3 top-1/2 transform -translate-y-1/2 text-muted-foreground w-4 h-4" />
        <input
          ref={inputRef}
          type="text"
          value={localValue}
          onChange={handleInputChange}
          placeholder={placeholder}
          // #1537 — placeholder text is not a reliable accessible name; give the
          // field an explicit label so screen readers announce its purpose.
          aria-label={placeholder}
          // #1786 — advertise the keyboard shortcut to assistive technologies
          aria-keyshortcuts="/"
          className="w-full pl-10 pr-10 py-3 bg-muted/30 border border-muted/50 rounded-lg
                   focus:outline-none focus:ring-2 focus:ring-primary/50 focus:border-primary/50
                   transition-all duration-200 text-sm placeholder:text-muted-foreground"
        />
        {/* #1786 — visible shortcut hint for sighted keyboard users */}
        {!localValue && (
          <span
            className="absolute right-3 top-1/2 transform -translate-y-1/2 text-xs text-muted-foreground/60 select-none pointer-events-none hidden sm:inline"
            aria-hidden="true"
          >
            /
          </span>
        )}
        {localValue !== value && (
          <div className="absolute right-10 top-1/2 transform -translate-y-1/2">
            <div className="w-2 h-2 bg-primary rounded-full animate-pulse" />
          </div>
        )}
        {localValue && (
          <button
            onClick={handleClear}
            className="absolute right-3 top-1/2 transform -translate-y-1/2 text-muted-foreground
                     hover:text-foreground transition-colors duration-200 p-1"
            aria-label="Clear search"
          >
            <X className="w-4 h-4" />
          </button>
        )}
      </div>
    </div>
  );
}