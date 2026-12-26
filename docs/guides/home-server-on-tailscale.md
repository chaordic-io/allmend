# A home server on Tailscale

Run `allmend-server` on a computer at home and reach it from your own devices over
[Tailscale](https://tailscale.com), with HTTPS through Tailscale's certificate. The desktop app syncs
with it, and your phone uses the web app the server serves, installed to its home screen and
working offline (docs/proposals/app-sync.md §3.19, §3.20; SPEC R-3.12.13 to R-3.12.15).

What this guide says of Tailscale's commands and of iOS Safari is from their documentation and
has not been checked on every version: docs/assumptions/app-sync.md lists what is still to confirm.

The server is reachable only from devices on your tailnet: nothing is opened to the internet.

## Why HTTPS, and why Tailscale's certificate

The web app needs a secure context: its sign-in is a `Secure` cookie (R-3.8.17), it keeps its
vaults in the browser's private file system (R-3.12.1), and it opens offline through a service
worker (R-3.12.13). Plain `http://` to a tailnet address is none of these. A self-signed certificate
is no way out: browsers register no service worker on a page whose certificate they don't trust, so
the app would neither install properly nor open offline, and Settings says so (R-3.12.16).

Tailscale gives each machine a certificate for its `*.ts.net` name from Let's Encrypt, which every
browser and the desktop app trust like any other.

## What you need

- A computer at home that stays on, with Docker and the compose plugin (deploy/README.md "Run it").
- Tailscale on that computer and on every device that uses Allmend, your phone included.
- In the Tailscale admin console, under DNS: **MagicDNS** on and **HTTPS Certificates** on.

The certificate's name, `<machine>.<tailnet>.ts.net`, is recorded in the public Certificate
Transparency logs, as every publicly trusted certificate is. Name the machine with that in mind.

## 1. Run the server

Follow deploy/README.md "Run it", with the machine's Tailscale address:

```sh
deploy/self-host.sh --port 8080 --public-url https://<machine>.<tailnet>.ts.net
```

That sets these in `deploy/.env`:

```sh
ALLMEND_SERVER_PUBLIC_URL=https://<machine>.<tailnet>.ts.net
ALLMEND_SERVER_BIND=127.0.0.1     # the default: only Tailscale on this machine reaches it
ALLMEND_SERVER_PORT=8080          # use the same port in `tailscale serve` below
ALLMEND_SERVER_SIGNUP=first-user  # the default: your account is the only one
```

Find the machine's full name with `tailscale status --self` (or in the admin console).
The compose file serves the web app at `/` (deploy/README.md "The web app").

## 2. HTTPS through Tailscale

Have Tailscale take HTTPS on port 443 for the machine's name and pass it on to the server:

```sh
sudo tailscale serve --bg 8080
tailscale serve status            # https://<machine>.<tailnet>.ts.net → http://127.0.0.1:8080
```

Tailscale gets the certificate on the first request and renews it itself. `--bg` keeps the setting
across restarts; `sudo tailscale serve --https=443 off` removes it.

Using your own reverse proxy instead (Caddy, nginx) works too: `tailscale cert
<machine>.<tailnet>.ts.net` writes the certificate and key for it to use, and you renew them
yourself.

Leave `trust_forwarded_for` off under `[proxy]` unless you know that Tailscale sets
`X-Forwarded-For` to the device's address: the server then counts its rate limits for every device
together, which is fine for one person.

## 3. Check it

From another device on the tailnet:

```sh
curl -fsS https://<machine>.<tailnet>.ts.net/readyz   # {"status":"ready"}
```

Then open `https://<machine>.<tailnet>.ts.net` in a browser: the web app's sign-in shows, and the
browser shows the address as secure. `make smoke` checks the server image itself (sign-in, sync,
the web app at `/`, an agent through `/mcp`) before you run it; run it on the machine that builds
the image.

## 4. Your devices

- **Desktop app:** Settings → Accounts → Sign in to a server, with
  `https://<machine>.<tailnet>.ts.net`. Create your account there the first time, then upload your
  vault (Settings → Vaults → Upload to server…).
- **Phone:** with the Tailscale app connected, open `https://<machine>.<tailnet>.ts.net` in Safari
  (iPhone) or Chrome (Android) and sign in. Settings → Vaults → Open from server… downloads your
  vault into the browser. Then add it to the home screen: in Safari, Share → Add to Home Screen; in
  Chrome, the menu → Add to Home screen (or Install app). From the home screen it opens offline,
  and on iPhone its storage is kept as an app's is.
- **Agents:** an agent's remote MCP client connects to `https://<machine>.<tailnet>.ts.net/mcp`
  from a device on the tailnet (SPEC 3.11, 3.13).

When the phone is away from home, the Tailscale app keeps reaching the server; without a
connection the app works on what it has, and syncs when the server can be reached again.

## Later: moving to the hosted service

Each server serves its own web app, so a phone installs the new server's web app afresh. The vault
moves with its history (Settings → Server, docs/proposals/app-sync.md §3.16), and each desktop
links its folder to the moved vault without downloading anything, as its files are the same
(§3.2a row 7).

## Backups and upgrades

As for any self-hosted server: deploy/README.md "Backups" and "Upgrading".
