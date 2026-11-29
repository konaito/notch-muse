import DOMPurify from "dompurify";
import { marked, type Token, type TokensList } from "marked";

/**
 * Renders a streaming Markdown reply without re-parsing what is already done.
 *
 * Completed blocks (every top-level block followed by another one) are parsed
 * once, sanitized, and kept as DOM nodes. Each update lexes only the text
 * after them and re-renders just the last, still-growing block.
 */
export type MdState = {
  blocks: { raw: string; el: HTMLElement }[];
  live: HTMLElement | null;
};

export const newMdState = (): MdState => ({ blocks: [], live: null });

const PURIFY = {
  FORBID_TAGS: ["img", "style", "iframe", "form", "input", "button", "video", "audio", "svg", "math"],
  FORBID_ATTR: ["style", "srcset"],
};

function toHtml(tokens: Token[], links: TokensList["links"]): string {
  const list = Object.assign([...tokens], { links }) as TokensList;
  return DOMPurify.sanitize(marked.parser(list, { gfm: true }), PURIFY);
}

export function renderMarkdown(container: HTMLElement, state: MdState, text: string, done: boolean): void {
  let stable = state.blocks.map((b) => b.raw).join("");
  if (!text.startsWith(stable)) {
    container.replaceChildren();
    state.blocks = [];
    state.live = null;
    stable = "";
  }
  const tokens = marked.lexer(text.slice(stable.length), { gfm: true });
  const finished = done ? tokens.length : Math.max(0, tokens.length - 1);
  for (let i = 0; i < finished; i++) {
    const token = tokens[i];
    const el = document.createElement("div");
    if (token.type !== "space") {
      el.innerHTML = toHtml([token], tokens.links);
      el.className = "fresh";
    }
    container.insertBefore(el, state.live);
    state.blocks.push({ raw: token.raw, el });
  }
  const rest = tokens.slice(finished);
  if (rest.length) {
    if (!state.live) {
      state.live = document.createElement("div");
      container.append(state.live);
    }
    state.live.innerHTML = toHtml(rest, tokens.links);
  } else if (state.live) {
    state.live.remove();
    state.live = null;
  }
}

/** Only web and mail links leave the app, and only to the default browser. */
export function openableHref(href: string | null): string | null {
  if (!href) return null;
  try {
    const url = new URL(href);
    return ["http:", "https:", "mailto:"].includes(url.protocol) ? url.href : null;
  } catch {
    return null;
  }
}
