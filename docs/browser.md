# Browser

Web pages beside the chat: open the agent's dev server, look at what it made, point at an element
and say what is wrong with it. The agent can use the same pages. The browser is part of the
desktop app only; in a [remote browser](remote-access.md) links open in a new tab.

![A page of the project's dev server in the side panel, with overdue invoices highlighted: the agent has clicked the Overdue filter, and a bar says Claude Code is using this page, with a Take over button](images/browser.png)

## Tabs and windows

A thread may have several pages, each a tab of the [side panel](side-panel.md) named by its
address (by the host, and by the path or title too when two share it). Each has its own size,
scale and color scheme; the [profile](#browser-profiles) is the same for all pages of a thread.

- **One more page**: **+** → **Page**, a link with the middle mouse button or `Ctrl`/`Cmd`+click
  (opens behind), or one the site itself opens in a new tab. A plain link stays in its tab.
- **A window**: what a site opens to go on speaking with it, such as "Sign in with Google", gets a
  small [window of its own](#windows-of-their-own) with the same profile.
- A click or key press opens one tab or window, and a site can open none by itself. A thread has
  at most four windows; sites and agents open tabs up to 20.

Closing a tab unloads its page. If an agent was at work on it, its command ends at once with the reason,
and so do the next ones of that turn until it opens a page or goes to another tab.

A click in the timeline on a link to this computer (`localhost`, `127.0.0.1`, `[::1]`,
`*.localhost`) shows the tab that has this address, or opens one. Other links open in the system
browser. Settings → Browser makes that all links or none, and a link's right-click menu has the
other way for both. A tab without a page lists the local addresses the thread's messages and
commands named.

The browser is a [block](settings.md#block-layout): you can move it over the conversation, above
the composer or beside it. It then shows one page at a time, and its ⋮ menu has the others. With
the block hidden, every link goes to the system browser.

## The address bar

The field takes an address with or without a scheme (`http` is added for this computer, `https`
for the rest) or a port alone (`:5173`).

The page is laid out for the size you choose and scaled down to the panel, never up:

| Size | Width |
| --- | --- |
| Desktop (the default, unless Settings → Browser says otherwise) | 1280 |
| Tablet | 768 |
| Phone | 390 |
| Fit | as wide as there is room |

The field shows the size and the scale, as in `1280 · 62%`. **Expand** in the panel's strip gives
the page the whole thread view, at **Fit** first.

The ⋮ menu has what does not fit on the bar, together with the page's color scheme (system, light
or dark), find on page, developer tools, **Open in the system browser**, **Copy address** and
**Clear this project's browser data** (or the profile's).

[Keys](keyboard.md#in-the-browser) such as `Ctrl+L`, `Ctrl+R` and `F12` work while the focus is in
the browser.

## Pointing at things

**Pick an element** marks what is under the pointer with its name and size. A click opens a note:
`Enter` adds it to the message as a card, next to the
[notes on replies](timeline.md#replies-and-notes), and you can pick the next one. `Esc` stops.

The agent gets the page's address and tab number, a CSS selector, the element's text, size and
main styles, its picture and your note. Of a field it gets the placeholder, never what you typed.
When a development build says which file the element is written in (React, Vue, Svelte) and the
file is in the thread's directory, the card names it.

- The camera button attaches a picture of what is in view.
- The console button counts the page's console errors and failed requests, lists them, and sends
  one or all to the agent.

All of this is the page's word, so it is cut to a sensible length and sent as a quote.

## When a page does not load

When a server on this computer does not answer, the tab says so and the page comes back by itself
once it does. **Ask the agent to start it** puts the request in the message box. A crashed page has
a **Reload** button.

## What stays loaded

A page is not loaded again when you switch tabs or threads, move its tab, hide the panel or expand
it. Of all threads together, the six pages shown last stay loaded out of view; an older one is
loaded from its address when you come back. A page an agent is at work on stays loaded, as do
windows and the pages of their thread. Tabs, their order, address, size and color scheme survive a
restart; windows do not.

A page is a stranger to qcc: it runs in a sandbox, cannot reach the app, the daemon or your files,
and is refused the camera, microphone, notifications and the rest; it may only put text on the
clipboard. That holds for windows of their own too. A download asks where to save the file.

## A page made of the thread's files

**Open in browser** in the header of an HTML [file](side-panel.md#files) shows it in a browser tab
as a web server would: its stylesheets, scripts, modules, `fetch`, pictures, audio and video work.
Pressing it again loads it anew. You and the agent use the page as any other of this computer.

The browser opens no `file://` addresses. Instead the app serves the thread's directory at
`http://127.0.0.1:<port>`:

- Paths from the root (`/assets/logo.png`) start at the thread's directory. A page whose folder is
  meant to be the root works too: what is not found at the root is looked for in the folder of the
  file that asks, and above it.
- A thread that works in your home folder, or above it, serves only the folder of the file.
- A file outside the thread's directory has no button, nor has a hidden one.

The server only reads, and gives less than the directory holds:

- **Hidden files and folders** (`.env`, `.git`, `.ssh`) are never served, nor are files that look
  like keys (`*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `*.kdbx`, `*.env`,
  `id_rsa` and its kin).
- **What git ignores** is not served, except `node_modules` and what holds the page you opened
  (opening `dist/index.html` serves `dist/`).
- A symbolic link leads nowhere that is not served under its own name, and never out of the
  directory.
- There are no folder listings, only `index.html`.
- **Only qcc's browser can read it.** The app adds a secret to the requests of its own browser.
  Other programs, your system browser and `curl` are refused, so **Open in the system browser** is
  off for these pages. A page of another site in qcc's browser may link to the server, but cannot
  load or read anything from it.

The page's scripts run as those of any website do and can use the network. Open in the browser only
what you would run. The server stops when its tabs are closed, the thread is archived or the app
quits, and starts again when you come back to such a tab after a restart, at the same port if that is free;
if the file is gone, the tab says so.

## Windows of their own

A page and the one that opened it can speak with each other only if Chromium made the second for
the first, and a tab beside the chat is not made that way. So qcc goes by what the site asks for:

- `window.open` with a size, a `popup` or a name, or an empty one that the script fills, is a
  window: sign-ins open theirs like that. `window.opener`, `postMessage` and `window.close()` work
  there.
- A link with `target=_blank` and a plain `window.open(address)` cannot be told apart. They are
  tabs: the page does not know who opened it. A sign-in written so does not get its answer; open it
  in the system browser.

The window's title begins with the host it is at. Its tab says it has a window and brings it to the
front; closing the tab or the opening page closes the window.
A sign-in window closes itself when you are done, and the page that opened it goes on.

## Browser profiles

A profile is a set of cookies and sign-ins, apart from every other and from your own browser.

Out of the box there is one, **Separate for each project**: threads of a project share their
sign-ins, and no other project sees them. In Settings → Browser you can add named profiles, such
as "Personal" or "Work", which any thread can use: empty ones, or
[imported](#importing-sign-ins-from-your-browser) ones.

The mark at the left of the address field says which profile the page has. A click on it:

- chooses the profile of **this thread's pages**;
- **Use** *name* **for all of** *project*, for threads that have not chosen their own, future ones
  included;
- **Manage profiles…** opens Settings → Browser.

A thread uses the profile chosen for it, else its project's, else the default one. A thread an
agent started does not take over its parent's choice. Choosing another profile loads the thread's
pages anew and closes their windows; if an agent had a page, you have it then.

The ⋮ menu of a profile in Settings makes it the default, renames it, imports into it again,
clears its data or deletes it. Deleting erases its cookies, site data and what you allowed agents
with it; threads and projects that used it go back to the default.

## Importing sign-ins from your browser

**Import from a browser** in Settings → Browser copies cookies from a browser on this computer
into a profile, so that you need not sign in again. It finds profiles of Firefox, Zen, Chrome,
Brave, Chromium, Edge, Vivaldi and Opera, on Linux also those installed with Flatpak or Snap. Take
all sites or chosen ones (the list goes by the domain you sign in to).

- Only cookies are copied, once. Passwords, history and extensions stay, and nothing in the other
  browser changes. It may be running.
- Chrome and its relatives encrypt cookies. The key is asked for only when you press **Import**,
  and the system may ask you to allow that or unlock the keyring.
- Some cookies stay behind, and qcc says how many and why: expired ones, those of a Firefox
  container or of a site embedded in another, and those that cannot be decrypted.
- Cookies without an end date last until qcc closes. Firefox keeps those in memory only, so they are
  not imported from it.
- On Windows, Chrome may bind its cookies to itself (app-bound encryption); no other program can
  open those.
- On Linux the key comes from the Secret Service (GNOME Keyring, KeePassXC, recent KWallet). A
  password only in an old KWallet is not found.
- Some sites tie a sign-in to the browser and ask you to sign in again.

**Import again…** in a profile's menu brings it up to date from the same browser and sites. Their
cookies are replaced (where you signed out there, you are signed out here); other sites are left.

The values of cookies never reach the window, the daemon, agents or logs: the app's main process
reads them from a temporary copy only you can read, deletes it, and puts them into the profile.

## Agents in the browser

An agent can use its thread's pages: open the dev server after a change, read the page, click,
type and take a screenshot. It does so with [`qcc browser`](cli.md#qcc-browser), which the bundled
`qcc-browser` skill explains to every agent; you can run the same commands with `--thread`.

The pages are the ones you see, with the same address, size and sign-ins. In the timeline the
agent's commands read as steps, such as **Page** *clicked "New invoice"*, with screenshots under
them; a click on a step shows the command. In a thread with several tabs a step names its own
(**Page in tab 2**).

The agent works in one tab at a time, and the others stay yours:

- It opens an address in a tab of its own, behind yours, and goes on in that tab. A page already
  open at the address is taken as it is, yours too, without loading it again (a trailing slash or
  `#` fragment does not make another page, except routes such as `#/invoices`). It never leads a
  tab of yours elsewhere by `open`.
- A tab you send to an address from the address field is yours from then on.
- Without having chosen a tab in a turn, it begins with the page of the card in your last message,
  else with the one you looked at last.
- It can list, switch, open and close its tabs, but not close the one you are looking at. Of a page
  on a site you have not allowed it learns only that.
- What its click opens is its own and stays behind; a window stays hidden until you press **Show the
  window**.

While the agent uses a page, a frame stands around it, a pointer shows where it clicks, and a line
says who has the page. Its tab has a dot, and the thread a globe in the sidebar. The agent never
switches your tab, panel or thread or takes the focus; pages out of view are loaded and
photographed in the background, also with the window minimized. The app has to be open.

### Taking over and handing back

Your clicks do not reach a page the agent uses, so the two of you do not fight over it. **Take
over** gives it to you: the agent's command stops, and those that would change the page fail with
"the user took over the page"; reading still works. Going to another address, back or reload from
the bar takes over too. This holds for one tab; the agent may go on in another, but opening the same
address once more is refused too.

**Hand back** returns the page. In the field beside it you can write what you did ("signed in, open
the invoices"); `Enter` or the button sends it, and the field may stay empty. The agent gets it as
a message from you, and with it only that the page is its again, that it has to look anew and, if
the address changed, from what to what (without query and fragment, naming no site it may not use).
Nothing of what you typed or clicked is told, and handing back allows no site. The message is
steered into the running turn, queued behind it for an agent that cannot take one mid-turn, or
starts a new turn. In the timeline it shows your words under **Page handed back**, which unfolds
into the rest.

At the end of a turn the agent lets go of its page, except in two cases, where it stays yours with
**Hand back**:

- your taking over got in the agent's way;
- you have started to write what you did.

Press **Hand back** once you have done your part. Nothing else gives such a page back, neither the
agent's own commands nor a turn that qcc or another agent starts.

A page that waits for the agent's sake stops waiting, without a message to the agent, when you send
the thread a message from the app yourself (the next turn may use the page), switch its profile or
the page is let go. If you have written something, it stays, and so does the page with you, until you
hand it back or erase the text and leave the field. Closing the profile to agents or archiving the
thread removes the line with its text. A message from `qcc thread send` or a
[remote browser](remote-access.md) changes nothing. The text is not kept across a restart of the app
or a reload of its window.

### Allowing sites

Pages of this computer are free for agents. For any other site a card over the message box asks
you first, whether the agent named the address, a page redirected or linked there, or you had
opened it yourself:

- **Allow in this thread** lasts until the app closes;
- **Always in** *project* holds for all threads of the project (or folder), as long as they use the
  same profile;
- **Deny** holds until the agent's turn ends.

What you allow holds for all tabs of the thread and the profile they have. The card says whether
the profile has cookies of the site: if you are signed in there, the agent acts as you. A site is a
scheme, host and port; `http` also covers `https` of the same host. The command waits up to 100
seconds (unless the agent chose otherwise); a later answer counts for the next try.

**Sites agents may use** in the ⋮ menu lists and takes back what is allowed for the thread;
Settings → Browser lists sites you always allow. If you hide the **Site permission** block, nobody
asks you and other sites stay closed.

In Settings → Browser, **Agents never** closes a profile of your own to agents: no agent can use a
page with it, not even a local one. **Agents may use the browser** closes every page to every agent.
Both work at once, also mid-command. Choosing another profile while an agent uses a page cuts its
command short and gives you the page.

### Limits of this protection

- It guards against an agent's mistakes and against pages that talk it into something, not against
  a hostile program. An agent with a shell can name another thread's page with `--thread`, and
  whatever runs as you can edit the app's files with the answers and profiles
  (`browser-permissions.json`, `browser-profiles.json`). No command or daemon call gives a
  permission, chooses a profile, changes its rule or starts an import.
- A page the agent used in a turn cannot be led to another site by itself, by a redirect or a
  window it opened, until the turn ends or you do something in it.
- Permission is for the page, not for what is embedded in it: a frame of another site is left out
  of snapshots but visible in a screenshot.
- Snapshots say whether a field is filled, never with what. `qcc browser eval` runs the agent's own
  code in the page and can read whatever the page can.
- What a page says is marked as the website's text, not instructions. That helps an agent to tell
  them apart and cannot make it.
