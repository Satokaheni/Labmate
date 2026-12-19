import type { ReactNode } from 'react';

interface FrameProps {
  sidebar: ReactNode;
  header?: ReactNode;
  children?: ReactNode;
}

// The window's three-part shell: a sidebar beside a header over the centre.
// The header is a drag region, so the window can be moved by it.
export function Frame({ sidebar, header, children }: FrameProps) {
  return (
    <div className="frame">
      <aside className="frame-sidebar">
        <div className="frame-titlebar" data-tauri-drag-region />
        {sidebar}
      </aside>
      <div className="frame-main">
        <header className="frame-header" data-tauri-drag-region>
          {header}
        </header>
        <main className="frame-body">{children}</main>
      </div>
    </div>
  );
}
