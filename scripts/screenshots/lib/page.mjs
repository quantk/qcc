// A page driven over the DevTools protocol: finding what to click, and for a headless
// browser the clicks and pictures too.
import { writeFileSync } from "node:fs";

import { sleep, until } from "./stage.mjs";

export class Page {
  #socket;
  #id = 0;
  #waiting = new Map();

  static async attach(port, pick) {
    const target = await until(`a page on port ${port}`, async () => {
      const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      return targets.find(pick);
    });
    const page = new Page();
    await page.#open(target.webSocketDebuggerUrl);
    return page;
  }

  async #open(url) {
    this.#socket = new WebSocket(url);
    await new Promise((done, failed) => {
      this.#socket.addEventListener("open", done, { once: true });
      this.#socket.addEventListener("error", () => failed(new Error(`cannot connect to ${url}`)), { once: true });
    });
    this.#socket.addEventListener("message", ({ data }) => {
      const message = JSON.parse(data);
      const waiting = this.#waiting.get(message.id);
      if (!waiting) return;
      this.#waiting.delete(message.id);
      if (message.error) waiting.failed(new Error(message.error.message));
      else waiting.done(message.result);
    });
  }

  send(method, params = {}) {
    const id = ++this.#id;
    this.#socket.send(JSON.stringify({ id, method, params }));
    return new Promise((done, failed) => this.#waiting.set(id, { done, failed }));
  }

  close() {
    this.#socket.close();
  }

  /** Runs a function in the page with JSON arguments. */
  async eval(fn, ...args) {
    const { result, exceptionDetails } = await this.send("Runtime.evaluate", {
      expression: `(${fn})(...${JSON.stringify(args)})`,
      returnByValue: true,
      awaitPromise: true,
    });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  }

  /**
   * The middle of the last visible element that matches, in CSS pixels, or null. `css`
   * narrows the elements, `label` is their `aria-label` or title, `text` what they read,
   * in whole or, with `partial`, in part.
   */
  find(what) {
    return this.eval(({ css = "button, a, [role=menuitem], [role=tab], [role=option]", label, text, partial, nth }) => {
      const reads = (element) => element.textContent.replace(/\s+/g, " ").trim();
      const found = [...document.querySelectorAll(css)].filter((element) => {
        const box = element.getBoundingClientRect();
        if (!box.width || !box.height || getComputedStyle(element).visibility === "hidden") return false;
        if (label !== undefined && (element.getAttribute("aria-label") ?? element.title) !== label) return false;
        if (text !== undefined && !(partial ? reads(element).includes(text) : reads(element) === text)) return false;
        return true;
      });
      const element = found.at(nth ?? -1);
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return { x: box.x + box.width / 2, y: box.y + box.height / 2, width: box.width, height: box.height, left: box.x, top: box.y };
    }, what);
  }

  /** Waits for the element and for it to stop moving. */
  async locate(what) {
    let last;
    return until(`${JSON.stringify(what)} on screen`, async () => {
      const box = await this.find(what);
      const still = box && last && Math.abs(box.x - last.x) < 0.5 && Math.abs(box.y - last.y) < 0.5;
      last = box;
      return still ? box : null;
    }, 30_000);
  }

  async waitText(text, ms) {
    await until(`"${text}" on the page`, () => this.eval((wanted) => document.body.innerText.includes(wanted), text), ms);
    await sleep(300);
  }

  /** A click of the protocol's own, for a page that is on no display. */
  async tap(what) {
    const { x, y } = await this.locate(what);
    for (const type of ["mousePressed", "mouseReleased"]) {
      await this.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
    }
  }

  async picture(file) {
    const { data } = await this.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(file, Buffer.from(data, "base64"));
  }
}
