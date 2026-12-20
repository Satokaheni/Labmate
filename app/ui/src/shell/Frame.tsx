// The window's layout: the sidebar beside the centre column. A narrow window turns the sidebar into
// a drawer over the centre. The sidebar's top strip is kept clear for the traffic lights.
import type { CSSProperties, ReactNode, RefObject } from 'react';

interface FrameProps {
  sidebar: ReactNode;
  /** The sidebar's width in px (the rail's when collapsed). */
  sidebarWidth: number;
  collapsed: boolean;
  narrow: boolean;
  drawerOpen: boolean;
  onCloseDrawer: () => void;
  sidebarRef?: RefObject<HTMLElement | null>;
  children?: ReactNode;
}

export function Frame({ sidebar, sidebarWidth, collapsed, narrow, drawerOpen, onCloseDrawer, sidebarRef, children }: FrameProps) {
  // A drawer that is closed is out of reach; an open drawer takes the page out of reach until it closes.
  const sidebarOut = narrow && !drawerOpen;
  const pageOut = narrow && drawerOpen;
  const style = { '--sidebar-width': `${sidebarWidth}px` } as CSSProperties;
  return (
    <div
      className="frame"
      style={style}
      data-narrow={narrow ? 'true' : 'false'}
      data-collapsed={collapsed ? 'true' : 'false'}
      data-drawer={drawerOpen ? 'open' : 'closed'}
    >
      <aside ref={sidebarRef} className="frame-sidebar" aria-label="Sidebar" inert={sidebarOut}>
        <div className="frame-titlebar" data-tauri-drag-region />
        {sidebar}
      </aside>
      {narrow && drawerOpen && <div className="frame-scrim" aria-hidden="true" onClick={onCloseDrawer} />}
      <div className="frame-main" inert={pageOut}>{children}</div>
    </div>
  );
}
