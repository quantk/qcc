import * as React from "react"

import { type Highlighter, loadHighlighter, loadedHighlighter } from "@/lib/highlighter"

export function useHighlightedCode(value: string, language: string) {
  // A trailing newline would render as an extra empty line.
  const code = value.endsWith("\n") ? value.slice(0, -1) : value
  const complete = code.slice(0, Math.max(0, code.lastIndexOf("\n")))
  const [loaded, setLoaded] = React.useState<{ language: string; highlighter: Highlighter | null } | null>(() => {
    const highlighter = loadedHighlighter(language)
    return highlighter?.remembers(complete) ? { language, highlighter } : null
  })
  const highlighter = loaded?.language === language ? loaded.highlighter : null

  React.useEffect(() => {
    let cancelled = false

    loadHighlighter(language)
      .then((next) => {
        if (!cancelled) {
          // Colors can wait for a frame of scrolling: a transition gives way to it between blocks.
          React.startTransition(() =>
            setLoaded((now) =>
              now?.language === language && now.highlighter === next ? now : { language, highlighter: next }
            )
          )
        }
      })
      .catch(() => {})

    return () => {
      cancelled = true
    }
  }, [language])

  // While the code streams only new lines are tokenized, from the last line's grammar state.
  const [done, setDone] = React.useState<{
    highlighter: Highlighter | null
    text: string
    lines: React.ReactNode[]
    state?: Parameters<Highlighter["highlight"]>[1]
  }>({ highlighter: null, text: "", lines: [] })

  let next = done

  if (next.highlighter !== highlighter || !code.startsWith(next.text)) {
    next = { highlighter, text: "", lines: [] }
  }

  const end = code.lastIndexOf("\n") + 1

  if (highlighter && end > next.text.length) {
    const result = highlighter.highlight(
      code.slice(next.text.length, end - 1),
      next.state
    )

    next = {
      highlighter,
      text: code.slice(0, end),
      lines: [...next.lines, ...result.lines],
      state: result.state,
    }
  }

  if (next !== done) {
    setDone(next)
  }

  // The last line is still being written, so it is tokenized on every render.
  const tail = code.slice(end)

  return React.useMemo(() => {
    if (!highlighter) {
      return code.split("\n")
    }

    return [...next.lines, highlighter.highlight(tail, next.state).lines[0]]
  }, [code, highlighter, next, tail])
}
