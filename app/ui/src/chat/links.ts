// Only web addresses are links. Anything else in an answer's markdown (a script address, a file
// path, a mail address) is plain text.

/** The address when it is http or https, or null when it is anything else. */
export function safeHref(href: string | undefined): string | null {
  if (!href) return null;
  try {
    const url = new URL(href);
    return url.protocol === 'http:' || url.protocol === 'https:' ? href : null;
  } catch {
    return null;
  }
}
