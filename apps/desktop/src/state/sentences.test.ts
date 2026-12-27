import { expect, it } from "vitest";

import { sentencesOf } from "./sentences";

const cut = (text: string, ...code: string[]) =>
  sentencesOf(
    text,
    code.map((each) => ({ start: text.indexOf(each), end: text.indexOf(each) + each.length })),
  ).map(({ start, end }) => text.slice(start, end));

it("cuts plain text in both languages", () => {
  expect(cut("Возврат — это платёж. Чек уходит позже!  Почему? Так надо…")).toEqual(["Возврат — это платёж.", "Чек уходит позже!", "Почему?", "Так надо…"]);
  expect(cut("It is done. “Really?” Yes.")).toEqual(["It is done.", "“Really?”", "Yes."]);
  expect(cut("Одно предложение без точки")).toEqual(["Одно предложение без точки"]);
  expect(cut("  \n ")).toEqual([]);
});

it("keeps names of files, versions and addresses whole", () => {
  for (const text of [
    "Правка в файл.rs и src/a.rs:12, версия 1.2.3 и v2.0.",
    "See README.MD, Node.js and a.Rs for 3.14.",
    "Открой https://example.com/?q=a.b&x=Y!z или a!=b, это важно.",
  ]) expect(cut(text)).toEqual([text]);
  expect(cut("Обнови до 1.2. Потом собери.")).toEqual(["Обнови до 1.2.", "Потом собери."]);
});

it("does not end at an abbreviation", () => {
  for (const text of [
    "Платёж, т. е. Возврат, и т. д. и т. п. в списке.",
    "Используй кеш, напр. Redis, см. Документацию.",
    "Use a cache, e.g. Redis, i.e. Something fast, vs. None.",
    "Это сказал А. С. Пушкин, г. Москва, см. рис. 5 и стр. 12.",
    "See fig. 3 and Dr. Smith.",
  ]) expect(cut(text)).toEqual([text]);
  expect(cut("Списки, код и т. д. Потом таблицы.")).toEqual(["Списки, код и т. д.", "Потом таблицы."]);
  expect(cut("Это было в 2026 г. Потом всё изменилось.")).toEqual(["Это было в 2026 г.", "Потом всё изменилось."]);
  expect(cut("The answer is no. Then we stop.")).toEqual(["The answer is no.", "Then we stop."]);
  expect(cut("It took 5 ms. Then it stopped.")).toEqual(["It took 5 ms.", "Then it stopped."]);
});

it("does not look into code, and may begin with it", () => {
  expect(cut("Run a. B! c now. foo is next.", "a. B! c", "foo")).toEqual(["Run a. B! c now.", "foo is next."]);
  expect(cut("Равно x. Дальше.", "x")).toEqual(["Равно x.", "Дальше."]);
});

it("goes on after what is closed, and ends with a line", () => {
  expect(cut("Проверь (почему?) потом ещё раз.")).toEqual(["Проверь (почему?) потом ещё раз."]);
  expect(cut("1. Собери проект")).toEqual(["1. Собери проект"]);
  expect(cut("Готово! 🎉")).toEqual(["Готово! 🎉"]);
  expect(cut("первая строка\nвторая строка")).toEqual(["первая строка", "вторая строка"]);
});
