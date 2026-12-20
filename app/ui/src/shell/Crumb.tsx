// The breadcrumb in the header: the folder, then the chat's title, or the rename field in its place.
import type { ReactNode } from 'react';

interface Props {
  folder: string;
  folderLabel: string;
  /** Shown in place of the title while the chat is renamed. */
  editor: ReactNode | null;
  title: string;
}

export function Crumb({ folder, folderLabel, editor, title }: Props) {
  return (
    <nav aria-label="Location" className="crumb">
      {folderLabel && (
        <>
          <span className="crumb-folder" title={folder}>
            {folderLabel}
          </span>
          <span aria-hidden="true">/</span>
        </>
      )}
      {editor ?? <span className="crumb-title" title={title}>{title}</span>}
    </nav>
  );
}
