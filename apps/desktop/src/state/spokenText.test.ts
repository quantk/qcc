import { describe, expect, it } from "vitest";

import { placeLive, placeSpeech } from "./spokenText";

/** `|` is the caret, `[…]` what is selected. The answer has the caret where it ends up. */
function say(field: string, spoken: string): string {
  const caret = field.indexOf("|");
  const start = caret >= 0 ? caret : field.indexOf("[");
  const end = caret >= 0 ? caret : field.indexOf("]") - 1;
  const text = caret >= 0 ? field.replace("|", "") : field.replace("[", "").replace("]", "");
  const placed = placeSpeech(text, start, end, spoken);
  return `${placed.text.slice(0, placed.to)}|${placed.text.slice(placed.to)}`;
}

describe("the first letter of what is said", () => {
  it("stays a capital where something begins", () => {
    expect(say("|", "Проверь сборку.")).toBe("Проверь сборку.|");
    expect(say("Готово. |", "Проверь сборку.")).toBe("Готово. Проверь сборку.|");
    expect(say("Is it done? |", "Then push.")).toBe("Is it done? Then push.|");
    expect(say("Он сказал «готово.» |", "Проверь.")).toBe("Он сказал «готово.» Проверь.|");
    expect(say("**Важно!** |", "Проверь.")).toBe("**Важно!** Проверь.|");
    expect(say("первая строка\n|", "Вторая.")).toBe("первая строка\nВторая.|");
    expect(say("План:\n- |", "Собрать.")).toBe("План:\n- Собрать.|");
    expect(say("План:\n2. |", "Собрать.")).toBe("План:\n2. Собрать.|");
    expect(say("- [x] |", "Build it.")).toBe("- [x] Build it.|");
    expect(say("Он сказал: «|»", "Проверь сборку.")).toBe("Он сказал: «Проверь сборку|»");
  });

  it("is a small one where the sentence goes on", () => {
    expect(say("Проверь |", "Сборку и тесты.")).toBe("Проверь сборку и тесты.|");
    expect(say("Fix the build, |", "Then push it.")).toBe("Fix the build, then push it.|");
    expect(say("Нужно сделать: |", "Сборку.")).toBe("Нужно сделать: сборку.|");
    expect(say("файлы (|)", "Все новые.")).toBe("файлы (все новые|)");
    expect(say("вот «|» и всё", "Это слово.")).toBe("вот «это слово|» и всё");
    expect(say("посмотри, т. е. |", "Проверь.")).toBe("посмотри, т. е. проверь.|");
    expect(say("some tools, e.g. |", "The linter.")).toBe("some tools, e.g. the linter.|");
    expect(say("/review |", "Последний коммит.")).toBe("/review последний коммит.|");
    expect(say("Only |", "A few.")).toBe("Only a few.|");
    expect(say("Тогда |", "Я проверю.")).toBe("Тогда я проверю.|");
  });

  it("stays in words that are written with it", () => {
    expect(say("Проверь |", "API и тесты.")).toBe("Проверь API и тесты.|");
    expect(say("Посмотри |", "CI.")).toBe("Посмотри CI.|");
    expect(say("push it to |", "GitHub.")).toBe("push it to GitHub.|");
    expect(say("сравни с |", "GPT-4.")).toBe("сравни с GPT-4.|");
    expect(say("поезд в |", "Санкт-Петербург.")).toBe("поезд в Санкт-Петербург.|");
    expect(say("and then |", "I will push.")).toBe("and then I will push.|");
    expect(say("and then |", "I'm done.")).toBe("and then I'm done.|");
    expect(say("ship it on |", "Friday.")).toBe("ship it on Friday.|");
    expect(say("запусти |", "Docker заново.")).toBe("запусти Docker заново.|");
  });

  it("is lost by names nothing tells from words", () => {
    expect(say("спроси у |", "Маши.")).toBe("спроси у маши.|");
    expect(say("restart |", "Docker.")).toBe("restart docker.|");
  });
});

describe("the period of what is said", () => {
  it("goes where the sentence goes on after it", () => {
    expect(say("Проверь | и запушь", "Сборку.")).toBe("Проверь сборку| и запушь");
    expect(say("Fix the |, then push", "Build.")).toBe("Fix the build|, then push");
    expect(say("Проверь |.", "Сборку.")).toBe("Проверь сборку|.");
    expect(say("нужно | 5 раз", "Повторить.")).toBe("нужно повторить| 5 раз");
    expect(say("это | — главное", "Сборка.")).toBe("это сборка| — главное");
    expect(say("запусти | `cargo test`", "Сначала.")).toBe("запусти сначала| `cargo test`");
    expect(say("|и запушь", "Проверь сборку.")).toBe("Проверь сборку| и запушь");
  });

  it("stays before another sentence, a new line and at the end", () => {
    expect(say("| Потом запушь.", "Проверь сборку.")).toBe("Проверь сборку.| Потом запушь.");
    expect(say("|\nпотом", "Проверь.")).toBe("Проверь.|\nпотом");
    expect(say("|  \nпотом", "Проверь.")).toBe("Проверь.|  \nпотом");
    expect(say("Проверь |", "Сборку.")).toBe("Проверь сборку.|");
  });

  it("is not taken from what is no mere period", () => {
    expect(say("| и запушь", "Готово?")).toBe("Готово?| и запушь");
    expect(say("| и запушь", "Ну...")).toBe("Ну...| и запушь");
    expect(say("тесты | и сборка", "Линтер и т. д.")).toBe("тесты линтер и т. д.| и сборка");
    expect(say("тесты |.", "Линтер и т. д.")).toBe("тесты линтер и т. д|.");
    expect(say("run | and push", "The tests, etc.")).toBe("run the tests, etc.| and push");
  });
});

describe("the spaces around what is said", () => {
  it("are there once", () => {
    expect(say("fix|", "The tests.")).toBe("fix the tests.|");
    expect(say("fix |now", "The tests")).toBe("fix the tests| now");
    expect(say("fix | now", "The tests")).toBe("fix the tests| now");
    expect(say("fix| now", "The tests")).toBe("fix the tests| now");
    expect(say("fix the [old] tests", "New.")).toBe("fix the new| tests");
    expect(say("[всё] сразу", "Ничего.")).toBe("Ничего| сразу");
  });

  it("are not put inside brackets and quotes or before a mark", () => {
    expect(say("fix (|) now", "All of it.")).toBe("fix (all of it|) now");
    expect(say('call it "|" now', "The thing.")).toBe('call it "the thing|" now');
    expect(say('call "it"| now', "The thing.")).toBe('call "it" the thing| now');
    expect(say("run `|`", "Make")).toBe("run `make|`");
    expect(say("done|!", "And pushed.")).toBe("done and pushed|!");
    expect(say("word|", ", then more")).toBe("word, then more|");
    expect(say("что-|", "То новое.")).toBe("что-то новое.|");
  });
});

describe("live text", () => {
  it("is words, first the settled and then the draft", () => {
    expect(placeLive("", 0, 0, { committed: "add a ", draft: " wave" }).words).toEqual([
      { text: "add", draft: false },
      { text: "a", draft: false },
      { text: "wave", draft: true },
    ]);
  });

  it("leaves the text alone until there are words", () => {
    expect(placeLive("as it is", 2, 2, { committed: "", draft: " " })).toEqual({ before: "as it is", words: [], after: "" });
  });

  it("looks as the text will when the recording is done", () => {
    const fields: [string, number, number][] = [["", 0, 0], ["Проверь и запушь", 7, 7], ["Проверь (это) потом", 9, 12], ["Готово. ", 8, 8]];
    for (const [text, start, end] of fields) {
      const said = "Сборку на CI.  И тесты.";
      const live = placeLive(text, start, end, { committed: "Сборку на CI.", draft: "И тесты." });
      const shown = live.before + live.words.map((word) => word.text).join(" ") + live.after;
      expect(shown).toBe(placeSpeech(text, start, end, said.replace(/\s+/g, " ")).text);
    }
  });
});
