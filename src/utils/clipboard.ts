/**
 * Copy text to the system clipboard with an off-screen textarea fallback for
 * non-HTTPS LAN web sessions where `navigator.clipboard` is unavailable.
 */
export async function copyTextToClipboard(text: string): Promise<void> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // Fall through to execCommand fallback if Clipboard API is blocked.
    }
  }

  if (typeof document !== 'undefined') {
    const textarea = document.createElement('textarea');
    textarea.value = text;
    textarea.readOnly = true;
    textarea.style.position = 'fixed';
    textarea.style.top = '-9999px';
    textarea.style.left = '-9999px';
    textarea.style.opacity = '0';

    document.body.appendChild(textarea);
    try {
      textarea.focus();
      textarea.select();
      textarea.setSelectionRange(0, text.length);
      const ok = document.execCommand('copy');
      if (ok) return;
    } finally {
      document.body.removeChild(textarea);
    }
  }

  throw new Error('Could not copy to clipboard. Please copy manually from the prompt preview.');
}

/**
 * Read plain text from the system clipboard.
 * Throws if the Clipboard read API is unavailable or blocked by the browser/WebView.
 */
export async function readTextFromClipboard(): Promise<string> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.readText) {
    try {
      return await navigator.clipboard.readText();
    } catch {
      throw new Error('Clipboard read unavailable');
    }
  }
  throw new Error('Clipboard read unavailable');
}
