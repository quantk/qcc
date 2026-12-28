# Remote access

Open qcc on a phone or a tablet in the same network: the daemon serves the app to a browser and
its API over a WebSocket, so you can see what the agents do and answer the one that waits for you
without walking to the computer. It is off until you turn it on, and only devices you paired get
in.

```sh
qcc remote enable          # listen on this computer's address in the local network, port 7470
qcc remote pair            # print a QR code: scan it with the phone's camera
qcc remote devices         # the paired devices, when and from where each last connected
qcc remote revoke <id>     # take a device's access away
qcc remote disable         # stop serving the network; devices stay paired
```

## Security: read this first

The gateway itself speaks **plain HTTP**. Unless you put a reverse proxy with HTTPS in front of
it ([below](#behind-a-reverse-proxy-with-https)), nothing between the phone and the computer is
encrypted:

- Anyone who can see the network's traffic — on the same Wi-Fi, or on a router or access point
  between you — can read what the app shows (threads, timelines, files the agents touched) and the
  device's token, and with the token act as that device: send messages to agents, approve their
  commands, start new agents, read any file your account can read. The API is as powerful as
  your shell.
- So turn it on **only in a network you trust**, such as your home network, and never in a café, a
  hotel, an office or any other network you share with strangers. Turn it off (`qcc remote
  disable`) when you take the computer elsewhere: it stays on across restarts.
- Revoke a device you lost or no longer use (`qcc remote revoke`), and any device whose link you
  may have shown to someone: the link holds its token.

A reverse proxy with HTTPS encrypts the way from the phone to the proxy; the way from the proxy to
the gateway stays plain HTTP, so keep the two in the same trusted network or on one machine. To
reach qcc from outside your home, use a VPN to your network rather than exposing the port.

What the gateway does to keep others out:

- Each device has its own token: 256 random bits. The daemon keeps only a SHA-256 hash of it (in
  `remote.json` in the data directory, readable by you alone), compares in constant time, and
  shows the token once, when the device is paired.
- Everything except the app's own files and the media links below needs the token: the WebSocket opens, but its first
  message must carry the token, or it is closed. Programs can send it as `Authorization: Bearer`
  on the upgrade instead. There are no cookies, so a page of another site cannot borrow the
  browser's access.
- A video or a sound is played through a link, because the browser's player cannot send the token.
  The app asks for one per file (`/media/…`), and **whoever has the link can read that file**
  while the link lasts: it is a long random name, forgotten after 24 hours without use, when the
  daemon restarts or remote access is turned off, and refused once its device is revoked. A link is
  given only for a video or sound file that the device can open anyway. A reverse proxy that logs
  request paths logs these links.
- After 10 wrong tokens from one address in five minutes (50 from all addresses together),
  further attempts are refused until the five minutes are over, even with a right token. Behind a
  reverse proxy every device comes from the proxy's address unless you trust the proxy (see
  [below](#the-devices-addresses)).
- Every request must name the gateway in its `Host`: an IP address or `localhost` with the
  gateway's port, or a name you allowed with `--host` or `--url`, with any port. That stops DNS rebinding,
  where a page of an attacker's domain made to resolve to your computer talks to the gateway from
  your own browser: the attacker's name is not on your list. A browser's request with an `Origin`
  must come from a page of the gateway itself, which stops other sites from opening a WebSocket to
  it.
- A device may not manage remote access (pair others, revoke, turn it off) and may not read
  secret values (`secret.reveal`), which would cross the network in the clear. For the same reason it
  has no [terminals](terminal.md) (the gateway refuses all of `terminal.*`) and cannot get the token
  of the MCP proxy (`mcp.endpoint`, which [`qcc mcp connect`](mcp.md) calls on the computer).
- [Notifications](#notifications-on-a-phone) are sent to an address the device gives. The daemon
  takes only an `https` address with a public name, connects only if the name leads to a public IP address
  and follows no redirects, so a device cannot make it send requests inside your network. The addresses and
  the key that signs the notifications are in `push.json` in the data directory, readable by you
  alone; the private key never leaves the daemon.
- For the same reason a device is shown the names, but not the values, of agents' environment
  variables and of MCP servers' variables and headers. A value left alone stays as it is on the
  computer, also when its variable or server is renamed; typing replaces it. A server's URL and
  command-line arguments are shown as they are, so keep keys out of them.

## Turning it on

```sh
qcc remote enable
qcc remote enable --listen 192.168.1.10:7470
qcc remote enable --listen 192.168.1.10 --host desktop.lan
```

Without `--listen` the daemon listens on the address this computer uses in its local network (the
one its default route goes out from), port 7470, and looks it up again every time it starts; it
refuses if that address is not in a private range (`10.x`, `172.16–31.x`, `192.168.x`, link-local).
`--listen` takes an address and a port, or an address alone for port 7470. It is remembered, as is
the gateway being on. `0.0.0.0` listens on every interface, VPNs and container bridges included;
only give it if you mean that.

Give the computer a fixed address so that paired links keep working: most routers can reserve an
address for a device (a "DHCP reservation" or "static lease" for the computer's MAC address). If
the address changes anyway, the devices stay paired; open the app at the new address, or pair
again.

`--host` adds a name the app may be opened by besides IP addresses, such as the name your router
gives the computer (`desktop.lan`) or an mDNS name (`desktop.local`); repeat it for several, and
give the full list each time, as it replaces the one before. A name that is not on the list is
refused (HTTP 421), so an attacker's domain cannot be pointed at your computer. A name on the list
is accepted with any port or none, as a reverse proxy sends it.

Running `qcc remote enable` again while the gateway is on changes it in place. With the same
address, new names and proxies apply at once and connected devices stay connected. With a new
address the gateway listens there and lets the old one go; if the new address cannot be used, the
command fails and the gateway keeps listening where it was.

If the daemon starts before the network is up, the gateway tries again every 30 seconds;
`qcc remote status` shows why it does not listen meanwhile.

## Behind a reverse proxy with HTTPS

A reverse proxy (Caddy, nginx, Traefik, …) on this computer or another one in your network can
give the app a name and HTTPS, such as `https://qcc.home.example` in front of
`http://192.168.1.10:7470`. Over HTTPS the page is a secure context: the browser offers to install
it as an app rather than only adding a shortcut to the home screen, and the token never crosses
the Wi-Fi in the clear.

Tell the gateway the proxy's address, and the proxy's own IP if you want to see the devices'
addresses:

```sh
qcc remote enable --url https://qcc.home.example --trusted-proxy 192.168.1.20
```

`--url` is the public address: the one devices open the app by. From then on `qcc remote pair`
and the QR code in the desktop app lead to it (`https://qcc.home.example/#pair=<token>`), so
scanning the code pairs the browser at the proxy's address at once; `qcc remote status` shows it
as `app:`. Its host name is let in as if given with `--host`, so it need not be given twice. It
takes `http` or `https` with a host and an optional port, and no path: the app lives at the root
of its address, so a proxy has to give it a name or a port of its own rather than a folder of
another site. It is remembered like the other settings, and running `enable` again changes it in
place without stopping the gateway; `--no-url` forgets it, and links lead to the gateway's own
address again. `qcc remote pair --url <URL>` makes one link to another address without changing
the setting. In the desktop app, Settings → Remote access has the same as **Public address**.

The proxy must:

- send everything to the gateway: the app's files under `/` and the API's WebSocket at `/ws`,
  passing on the WebSocket upgrade (`Upgrade` and `Connection` headers, HTTP/1.1 to the gateway);
- keep the `Host` the browser sent (`qcc.home.example`), so that it matches `--host` and the
  browser's `Origin`; a proxy that sends the gateway's own address instead gets HTTP 403 for the
  WebSocket;
- not close the WebSocket before the gateway's keepalive comes: the connection stays open as
  long as the app is, and while nothing happens the gateway sends a WebSocket ping every 25
  seconds, which the browser answers with a pong. A proxy's idle timeout of a minute (nginx's
  default) is therefore enough; longer ones do no harm. A device that leaves two pings in a row
  unanswered, such as a phone that dropped off the network, is disconnected.

The browser keeps the pairing for the address it was paired at, so a phone paired at the
gateway's own address is not paired at the proxy's: set the public address first, or pair it
again there.

Caddy keeps `Host`, passes WebSockets and does not time them out by itself:

```caddy
qcc.home.example {
	reverse_proxy 192.168.1.10:7470
}
```

nginx needs the upgrade spelled out. Its default timeouts of 60 seconds outlast the pings; the
two `proxy_*_timeout` lines only leave room for a slow network:

```nginx
map $http_upgrade $connection_upgrade {
    default upgrade;
    ''      close;
}

server {
    listen 443 ssl;
    server_name qcc.home.example;
    ssl_certificate     /etc/ssl/qcc.home.example.crt;
    ssl_certificate_key /etc/ssl/qcc.home.example.key;

    location / {
        proxy_pass http://192.168.1.10:7470;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_read_timeout 5m;
        proxy_send_timeout 5m;
    }
}
```

In Nginx Proxy Manager, turn on **Websockets Support** for the proxy host (it sets the upgrade
headers and keeps `Host`); the default timeouts then work too. To give them room as above, put
these lines in the host's **Advanced** tab, under Custom Nginx Configuration:

```nginx
proxy_read_timeout 5m;
proxy_send_timeout 5m;
```

### The devices' addresses

The gateway sees every request behind a proxy coming from the proxy. By default it believes no
`X-Forwarded-For` header, since anyone could write one: then the limit on wrong tokens counts all
devices as one address (a few wrong tries from anywhere slow down every device for five minutes),
and the list of devices shows the proxy's address for each. `--trusted-proxy <ip>` (repeatable,
replaces the list) names proxies whose `X-Forwarded-For` the gateway believes; for requests from
them it takes the last address there that is not itself a trusted proxy. Give only the proxy's
exact address, and make sure the proxy sets or appends the header (Caddy does by itself; nginx with
the line above).

## Pairing a phone

1. On the computer, `qcc remote enable` (once), then `qcc remote pair`, optionally with
   `--name "My phone"`. It prints a QR code and the link it encodes,
   `http://<address>:7470/#pair=<token>`, or the public address set with `--url` (see
   [above](#behind-a-reverse-proxy-with-https)) in place of the gateway's.
2. Scan the code with the phone's camera and open the link. The app stores the token in the
   browser's local storage and takes it out of the address bar at once, so it is not left in the
   history of the page or in a bookmark.
3. Bookmark the page or add it to the home screen.

In the desktop app, **Settings → Remote access** does the same: turn it on (an address to listen on,
or this computer's own), **Pair a device** shows the QR code and the link once, and the list of
devices, with when and from where each last connected, has **Revoke** on each. The tab warns that the
traffic is plain HTTP, and the palette has "Remote access".

A browser without a token (or whose token was revoked) asks for the pairing link: paste it, or
the bare token. On iOS, a page added to the home screen keeps its own storage apart from Safari's,
so pair it again from the home screen app by pasting the link. Settings → This device in the
browser forgets the pairing; that does not revoke it on the computer.

`qcc remote pair --json` prints the device, the token and the link for scripts. The daemon's log
gets a line with the id and the name of each device paired or revoked.

## The app in a browser

![Three screens of a phone's browser: the thread list with one thread waiting, a permission request with Allow and Deny, and a lead thread's report on its children](images/remote.png)

It is the same app as the desktop window. On a narrow screen it shows one column: the thread list,
and what you open from it with a **Threads** button back to the list; a thread's side panel opens
over it. A thread that waits for you shows its question or approval in the timeline, answered as
in the window; the composer sends messages, and attaches files picked or pasted on the phone. On a
touch screen opening a thread leaves the keyboard down until you tap the message box or reply.

On a phone a bar of tabs at the bottom stays under the thread list and every screen: **Threads**,
then the screens at the sidebar's foot (Automations, MCP servers, Skills, Settings, in the layout's
order). Five fit; when the layout or plugins put more there, the fifth tab is **More** with the rest.
Pressing the current tab again draws its screen afresh, at its top; on Threads it scrolls the list to
the top. Inside a thread the bar gives way to the message box: the Threads button at the top, or the
system's back (Android's back, Safari's swipe from the left edge), returns to the list. Archived
threads are a row at the end of the list ("Archived · 3") and are found by search. Metrics and the
other screens of the top row are buttons in the header. A press and hold on a thread opens its menu,
on a group's heading the group's actions.

What needs the desktop app's backend is left out in a browser:

- opening a thread or a file in your editor or another program;
- the update check and the About tab;
- the in-app browser: links open in a new tab;
- Browse… buttons for folders and programs: type the path instead;
- dropping files from the computer's file manager onto the composer;
- plugin views drawn from a plugin's own web page (views made of qcc's UI nodes work).

[Interactive mockups](timeline.md#interactive-mockups) run only in Chrome 152 or later and browsers
built on it, such as Edge: others, Firefox and Safari among them, cannot keep a page's scripts off
the network, so there the page is drawn without them. On a phone the scripts wait for **Run**, as a
page that hangs may hang the app's tab with it. In a computer's browser it hangs only the other
mockups of the tab; stop it and reload the tab.

The zoom, the timeline text size, the panel widths and the Vim mode are the device's own, kept by the daemon
apart from the computer's and from other devices' (`qcc desktop set zoom 90% --device phone`); the
layout, the editor and the rest are shared. See
[Settings kept by the daemon](settings.md#settings-kept-by-the-daemon).

The browser keeps the connection open and reconnects by itself, at once when the page comes back
to the foreground, as phones suspend pages in the background. Notifications come without it.

## Notifications on a phone

A paired phone, tablet or browser can be told when an agent finishes its turn, fails or waits for
you, also while the app is closed. On the device, open **Settings → Notifications**, turn on
**Notifications on this device** and allow them when the browser asks. A notification has the
thread's title, what happened and the start of the agent's last message or question; tapping it
opens the thread. A newer one about the same thread takes the place of the older, and opening the
thread clears it.

It takes:

- **HTTPS**: browsers push only to pages that came over it, so put
  [a reverse proxy](#behind-a-reverse-proxy-with-https) in front of the gateway. Over plain HTTP the
  switch is off and says so.
- On an iPhone or iPad, **the app on the Home Screen** (Share → Add to Home Screen), opened from
  there: Safari's own tabs get none. The app on the Home Screen has to be
  [paired by itself](#pairing-a-phone).
- **The computer's way out to the internet**: the daemon sends to the push service of the browser's
  maker, directly, without the proxy of `HTTPS_PROXY`. The phone needs only the internet for the
  notification, but to open the thread it must reach qcc, so away from home connect the VPN first.

What is told is decided in one place for the computer and the phones, the settings of the `notify`
plugin (see [Notifications](desktop.md#notifications)). A thread you are looking at, on the computer
or on any device, is not pushed: it is on the screen, the window has focus and you did something
there in the last two minutes. A phone that is off or out of reach gets what it missed when it is
back, for up to a day.

The switch is each device's own. **Forget the pairing**, `qcc remote revoke` and the switch end its
notifications; while remote access is off (`qcc remote disable`) nothing is sent. If you blocked
notifications for the site, the browser does not ask again: allow them in its settings for the site.

What leaves your network: the push service (Google's for Chrome, Mozilla's for Firefox, Apple's for
Safari) passes on the notification **encrypted for that browser** and cannot read it. It sees when
one is sent, its size, your network's address and that qcc sends it. The text is readable on the
device, on its lock screen too unless you hide it in the system's settings.

## Where the app's files come from

The daemon serves the desktop app's built frontend from a folder: `--web-dir` (or `QCC_WEB_DIR`)
of `qccd`, else `web` beside the `qccd` binary, else `../share/qcc/web` from it. `./dev app`
copies the frontend to `~/.local/lib/qcc/web`, and the Nix package `desktop` (the default one)
keeps it in `share/qcc/web` and points its `qccd` there. The dev daemon of `./dev` uses
`apps/desktop/dist`, made by `pnpm build` in `apps/desktop`. The release bundles (`.deb`,
AppImage) and the `qcc` package (CLI and daemon only) do not have it yet: there `qcc remote
status` says the browser app is not found, and only the WebSocket API is served.

## Protocol

The methods behind the commands are `remote.status`, `remote.enable` (`listen`, `hosts`,
`trusted_proxies`, `public_url`: an empty string forgets it), `remote.disable`, `remote.pair`
(`name`, `url`; returns the device, the token and the link) and
`remote.revoke` (`device`: an id, or a name only one device has). A device's WebSocket at `/ws`
carries the same line-delimited JSON-RPC as the unix socket, one message per frame, after the
first frame `{"auth": "<token>"}` is answered with `{"auth": "ok", "device": "<id>"}`. The gateway
closes it with code 4401 for a wrong or revoked token, 4429 while too many wrong tokens were
tried, and 1001 when remote access is turned off. On a device's connection, `desktop.get` and
`desktop.set` without a `device` mean that device's settings, and `desktop.updated` about its
screen settings reaches only its own connections. `thread.file_link` (`thread_id`, `path`) is for
a device's connection only: it answers with the path of a [media link](#security-read-this-first),
which is read with `GET` and takes `Range`.

`push.status`, `push.subscribe` (`endpoint`, `p256dh`, `auth`: what the browser's `PushManager`
gives) and `push.unsubscribe` are for a device's connection only, about its one Web Push
subscription; each answers with the daemon's public VAPID key and the address subscribed.
`attention.set` (`thread_id`, or nothing) tells which thread the user looks at on this connection; the
daemon forgets it when the connection ends.
