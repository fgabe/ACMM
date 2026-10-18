// Turn GameBanana's description HTML into a safe subset for display.
// Anything not on the allow-list is unwrapped (text kept) or dropped.

const KEEP = new Set(['P', 'BR', 'B', 'STRONG', 'I', 'EM', 'U', 'S', 'UL', 'OL', 'LI', 'H1', 'H2', 'H3', 'H4', 'BLOCKQUOTE', 'CODE', 'PRE', 'A', 'HR', 'SPAN', 'DIV']);
const DROP = new Set(['SCRIPT', 'STYLE', 'IFRAME', 'OBJECT', 'EMBED', 'FORM', 'INPUT', 'BUTTON', 'TEXTAREA', 'SELECT', 'VIDEO', 'AUDIO', 'SVG', 'MATH', 'LINK', 'META']);

function clean(node: Node, doc: Document): Node | DocumentFragment | null {
  if (node.nodeType === Node.TEXT_NODE) return doc.createTextNode(node.textContent ?? '');
  if (node.nodeType !== Node.ELEMENT_NODE) return null;
  const el = node as Element;
  if (DROP.has(el.tagName)) return null;

  const children = doc.createDocumentFragment();
  el.childNodes.forEach((c) => {
    const k = clean(c, doc);
    if (k) children.appendChild(k);
  });
  if (!KEEP.has(el.tagName)) return children;

  const out = doc.createElement(el.tagName.toLowerCase());
  if (el.tagName === 'A') {
    const href = el.getAttribute('href') ?? '';
    if (/^https?:\/\//i.test(href)) out.setAttribute('data-href', href);
  }
  out.appendChild(children);
  return out;
}

export function sanitize(html: string): string {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const out = document.createElement('div');
  doc.body.childNodes.forEach((n) => {
    const k = clean(n, document);
    if (k) out.appendChild(k);
  });
  return out.innerHTML;
}
