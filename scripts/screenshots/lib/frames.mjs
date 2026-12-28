// The gallery, frame by frame. They tell one story and share a sandbox: a frame is
// taken where the story stands after those before it, so taking one alone plays them
// too. `shot` is null when the frame itself is not wanted.
import { events, idle, openInPanel, pace, panel, question, select, spawn, spawnLead, thread } from "./scene.mjs";
import { sleep, until } from "./stage.mjs";

export function story(stage, app) {
  const width = (pixels) => stage.qcc("desktop", "set", "side-panel-width", String(pixels));
  const toEnd = async () => {
    if (await app.page.find({ label: "Scroll to end" })) await app.click({ label: "Scroll to end" });
  };
  let lead;

  return [
    [
      "agents",
      async (shot) => {
        pace(0.3);
        stage.hold("csv");
        lead = await spawnLead(stage);
        await select(app, "Prepare release");
        const due = await thread(stage, "Due date filter");
        const asked = await question(stage, due.id);
        const rounding = await thread(stage, "Fix total rounding");
        await idle(stage, rounding.id);
        if (shot) {
          await width(470);
          await openInPanel(app, "Agents");
          await app.page.waitText("cat invoices.csv");
          await shot();
        }
        await stage.qcc("interaction", "resolve", due.id, asked, "--option", "allow");
        stage.release("csv");
        await idle(stage, lead);
      },
    ],
    [
      "orchestration",
      async (shot) => {
        if (!shot) return;
        await select(app, "Prepare release");
        await panel(app, false);
        await toEnd();
        await app.page.waitText("All subthreads completed");
        await shot();
      },
    ],
    [
      "timeline",
      async (shot) => {
        if (!shot) return;
        await width(400);
        await select(app, "Fix total rounding");
        await panel(app, true);
        // The first tab of the panel is the thread's summary, which leads on to the window.
        await app.click({ css: "[role=tab]", nth: 0 });
        await app.click({ text: "What is in it, request by request" });
        await toEnd();
        await app.page.waitText("Request history".toUpperCase());
        await shot();
      },
    ],
    [
      "changes",
      async (shot) => {
        if (!shot) return;
        await width(560);
        const child = await thread(stage, "CSV export");
        const comment = "Write the total with two decimals, even for round sums.";
        await stage.qcc("comment", "add", "--thread", child.id, "invoicer/export.py", "17", comment);
        await select(app, "CSV export");
        await openInPanel(app, "Changes");
        await app.click({ label: "Next comment" });
        await app.page.waitText(comment);
        await app.page.eval((text) => {
          const leaf = [...document.querySelectorAll("*")].filter((e) => !e.children.length && e.textContent === text).at(-1);
          leaf.scrollIntoView({ block: "center" });
          // Off the middle by a part of a line: the first line under the file's name is whole.
          let scroller = leaf.parentElement;
          while (scroller.scrollHeight <= scroller.clientHeight) scroller = scroller.parentElement;
          scroller.scrollTop -= 9;
        }, comment);
        await shot();
      },
    ],
    [
      "browser",
      async (shot) => {
        await width(620);
        stage.hold("browser");
        const id = await spawn(stage, "Make overdue invoices stand out\n\nThey are easy to miss on the web page (`python3 -m invoicer.web`). Check it in the browser.", "--model", "sonnet");
        await select(app, "Make overdue");
        await until("the agent to use the page", async () =>
          (await events(stage, id)).some((e) => e.type === "item/completed" && e.item.text?.startsWith("They stand out")),
        );
        if (shot) {
          await panel(app, true);
          await app.click({ css: "[role=tab]", text: "localhost:", partial: true });
          // The click on the Overdue filter has to be on the page before the picture.
          await until("the filtered page", async () => (await stage.qcc("browser", "tabs", "--thread", id)).includes("show=overdue"));
          await toEnd();
          await sleep(1500);
          await shot();
        }
        stage.release("browser");
        await idle(stage, id);
      },
    ],
    [
      "terminal",
      async (shot) => {
        await width(500);
        const id = await spawn(stage, "Fix the rounding, tests on watch\n\nOne test fails. Keep the tests running while you work, so I can watch.", "--model", "sonnet");
        await select(app, "Fix the rounding");
        await idle(stage, id);
        if (!shot) return;
        await panel(app, true);
        await app.click({ css: "[role=tab]", text: "tests", partial: true });
        await toEnd();
        await sleep(1500);
        await shot();
      },
    ],
    [
      "mcp",
      async (shot) => {
        if (!shot) return;
        await app.click({ label: "MCP servers" });
        await app.page.waitText("playwright");
        await shot();
      },
    ],
    [
      "skills",
      async (shot) => {
        if (!shot) return;
        await app.click({ label: "Skills" });
        // qcc's own group starts open and the agent's folded: the other way round here.
        for (const group of ["qcc", "Claude Code"]) {
          await app.click({ css: "[data-slot=skill-group] button", text: group, partial: true, nth: 0 });
        }
        await app.click({ css: "[data-slot=skill-row-button]", text: "commit-style", partial: true });
        await app.page.waitText("Summary line");
        await shot();
      },
    ],
    ["remote", null],
  ];
}
