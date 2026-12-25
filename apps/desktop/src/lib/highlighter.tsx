import * as React from "react"
import type { GrammarState, HighlighterCore } from "shiki/core"

import { Recent } from "./recent"
import { createShiki, getLanguage, languages } from "./shiki"

export type HighlightToken = { content: string; style: React.CSSProperties }

type Highlighted = { lines: React.ReactNode[]; state?: GrammarState }

export const TOKEN_CLASS = "text-(--shiki-light) dark:text-(--shiki-dark)"

let highlighter: Promise<HighlighterCore> | undefined

// Loaded with the first highlighted block, so shiki stays out of the main chunk.
function getHighlighter() {
  highlighter ??= createShiki()
  return highlighter
}

// A list that draws only what is in view draws the same code again each time it comes back;
// tokenizing it again then would hold up the scrolling. Weighed by characters of code.
const REMEMBERED = 500_000
const tokensOf = new Recent<HighlightToken[][]>(REMEMBERED)
const highlightedOf = new Recent<Highlighted>(REMEMBERED)

const loaded = new Map<string, Highlighter>()

export type Highlighter = ReturnType<typeof highlighterOf>

/** The highlighter of a language if it is loaded by now, for a first render already in colors. */
export function loadedHighlighter(language: string): Highlighter | null {
  const lang = getLanguage(language)
  return (lang && loaded.get(lang)) || null
}

// Null for a language that is not listed.
export async function loadHighlighter(language: string): Promise<Highlighter | null> {
  const lang = getLanguage(language)

  if (!lang) {
    return null
  }

  const ready = loaded.get(lang)
  if (ready) {
    return ready
  }

  const shiki = await getHighlighter()

  if (lang !== "ansi" && !shiki.getLoadedLanguages().includes(lang)) {
    await shiki.loadLanguage(languages[lang])
  }

  // Two blocks may have waited for the same language.
  const made = loaded.get(lang) ?? highlighterOf(shiki, lang)
  loaded.set(lang, made)
  return made
}

function highlighterOf(shiki: HighlighterCore, lang: NonNullable<ReturnType<typeof getLanguage>>) {
  const themes = { light: "github-light", dark: "github-dark" }
  const keyOf = (code: string) => `${lang}\0${code}`

  return {
    /** Whether `tokens` and `highlight` of this code cost nothing. */
    remembers(code: string): boolean {
      return tokensOf.has(keyOf(code)) || highlightedOf.has(keyOf(code))
    },
    // For views that draw tokens themselves (and may cut them further, as the file viewer does for decorations).
    tokens(code: string): HighlightToken[][] {
      const key = keyOf(code)
      const known = tokensOf.get(key)
      if (known) return known
      const tokens = shiki
        .codeToTokens(code, { lang, themes, defaultColor: false })
        .tokens.map((line) =>
          line.map((token) => ({ content: token.content, style: token.htmlStyle as React.CSSProperties }))
        )
      tokensOf.set(key, tokens, code.length)
      return tokens
    },
    // Pass the returned grammar state back to continue where the code left off.
    highlight(code: string, state?: GrammarState): Highlighted {
      const key = keyOf(code)
      const known = state ? undefined : highlightedOf.get(key)
      if (known) return known
      const tokenize = (text: string) =>
        shiki.codeToTokens(text, { lang, themes, defaultColor: false, grammarState: state }).tokens

      // ANSI has no grammar state, so each line is tokenized alone and gets the same
      // colors whether it arrives in one piece or streams.
      const tokens =
        lang === "ansi"
          ? code.split("\n").flatMap((line) => tokenize(line))
          : tokenize(code)

      const highlighted: Highlighted = {
        lines: tokens.map((line) =>
          line.map((token, index) => (
            <span
              key={index}
              style={token.htmlStyle as React.CSSProperties}
              className={TOKEN_CLASS}
            >
              {token.content}
            </span>
          ))
        ),
        state: shiki.getLastGrammarState(tokens),
      }
      if (!state) highlightedOf.set(key, highlighted, code.length)
      return highlighted
    },
  }
}
