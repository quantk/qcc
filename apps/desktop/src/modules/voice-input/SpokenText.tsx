import { type RefObject, useLayoutEffect, useReducer, useRef } from "react";

import { type LiveSpeech, aroundSpeech, liveWords } from "../../state/voiceInput";
import { cn } from "@/lib/utils";

type Field = { input: RefObject<HTMLTextAreaElement | null>; text: string; className: string };

/** The look of a field whose text is drawn by `LiveText` over it: only its caret stays its own. */
export const underLiveText = "text-transparent caret-foreground placeholder:text-transparent";

const layer =
  "pointer-events-none overflow-hidden text-left break-words whitespace-pre-wrap [grid-area:1/1] timeline-text-input text-base md:text-sm";

/**
 * A field's text with what is being said at its caret. None of it is in the field yet, so that
 * dropping the recording leaves the text and its undo history as they were.
 */
export function LiveText({ input, text, live, className }: Field & { live: LiveSpeech }) {
  const box = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLSpanElement>(null);
  const [, moved] = useReducer((count: number) => count + 1, 0);
  useLayoutEffect(() => {
    document.addEventListener("selectionchange", moved);
    return () => document.removeEventListener("selectionchange", moved);
  }, []);
  const words = liveWords(live);
  // The newest words stay in view in a message too long to show whole.
  useLayoutEffect(() => {
    const element = box.current;
    if (!element || !end.current) return;
    const bottom = end.current.offsetTop + end.current.offsetHeight;
    element.scrollTop = Math.max(0, bottom - element.clientHeight + 8);
    // The field scrolls on its own, so there its caret would stand in a wrong line.
    const field = input.current;
    if (field) field.style.caretColor = element.scrollHeight > element.clientHeight ? "transparent" : "";
  }, [input, words.length, text]);
  useLayoutEffect(() => {
    const field = input.current;
    return () => void (field && (field.style.caretColor = ""));
  }, [input]);
  const element = input.current;
  const { before, after } = aroundSpeech(
    text,
    element?.selectionStart ?? text.length,
    element?.selectionEnd ?? text.length,
    live,
  );
  return (
    <div ref={box} aria-hidden data-slot="live-text" className={cn(layer, "relative text-foreground", className)}>
      {before}
      {words.map((word, index) => (
        // By position: a word that is heard better changes in place, only new ones fade in.
        <span
          key={index}
          data-draft={word.draft || undefined}
          className="animate-in transition-colors duration-300 fade-in-0 data-draft:text-muted-foreground motion-reduce:animate-none motion-reduce:transition-none"
        >
          {index > 0 && " "}
          {word.text}
        </span>
      ))}
      <span ref={end} />
      {after}
      {/* A last line that is empty has no height otherwise. */}
      {"\u200b"}
    </div>
  );
}

/** Marks for a moment what has just been put in, behind the field's own text. */
export function JustSpoken({ input, text, from, to, className }: Field & { from: number; to: number }) {
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const field = input.current;
    const element = box.current;
    if (!field || !element) return;
    const follow = () => {
      element.scrollTop = field.scrollTop;
    };
    follow();
    field.addEventListener("scroll", follow);
    return () => field.removeEventListener("scroll", follow);
  }, [input]);
  return (
    <div ref={box} aria-hidden className={cn(layer, "text-transparent", className)}>
      {text.slice(0, from)}
      <mark className="animate-out rounded-xs bg-primary/25 text-transparent delay-1200 duration-600 fill-mode-forwards fade-out-0 motion-reduce:duration-0">
        {text.slice(from, to)}
      </mark>
      {text.slice(to)}
      {"\u200b"}
    </div>
  );
}
