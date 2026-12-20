// The search box. It filters the chats by title; Esc clears it.
import { Search } from 'lucide-react';

interface Props {
  value: string;
  onChange: (value: string) => void;
}

export function SearchField({ value, onChange }: Props) {
  return (
    <label className="search">
      <Search size={14} aria-hidden="true" />
      <input
        type="search"
        aria-label="Search chats"
        placeholder="Search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Escape' && value !== '') {
            e.preventDefault();
            onChange('');
          }
        }}
      />
    </label>
  );
}
