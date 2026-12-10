# Spike: how people sign in to Tuesday

> **Decision 2026-12-10:** v1 uses your **personal API token** (saved in the Keychain). This OAuth design is parked until Tuesday is shared with other people. The daily-cap findings in section 2 still apply, because personal tokens count towards the cap too.

Researched 2026-12-10 from monday.com's developer docs and its live sign-in configuration (`https://auth.monday.com/.well-known/oauth-authorization-server`). Nothing was registered or changed on monday.com.

**Verdict:** Tuesday needs a **small server of its own** (a "broker") to sign people in, because monday.com requires a secret that a desktop app can't keep. The same server should later receive monday.com's change notifications (webhooks), because **the daily API call cap on Standard plans is too low for polling**.

## 1. monday.com's sign-in rules (OAuth 2.1)

| Rule | What it means for Tuesday |
|---|---|
| **The client secret is required** to swap the sign-in code for a token. The live config accepts only `client_secret_post` or `client_secret_basic`, with no public-client option. The docs say: "Never expose it in client-side code." | The desktop app can't do the swap itself. A server has to hold the secret. |
| **PKCE is required** (S256 only). | Good: the app creates the PKCE verifier, so a stolen sign-in code is useless on its own. |
| **Redirect URLs must be HTTPS** and registered exactly. "Plain HTTP is only allowed for localhost during development." | The app can't receive the redirect directly in production. The broker's HTTPS page receives it and passes it on to the app. |
| **Access tokens expire** (about 24 h in the example). **Refresh tokens rotate**: each one works once, and reusing an old one "revokes every token issued for that authorization". | The app must refresh only one at a time and save the new pair straight away, or it risks signing the user out. |
| **Private apps** work only inside your own account. **Public apps** can be shared with chosen accounts by link, with no marketplace listing needed. | Register Tuesday as a **public, unlisted app** so people in other accounts can use it. |
| From API version **2027-04**, only OAuth 2.1 tokens are accepted (legacy OAuth 2.0 tokens stop working). | Build on 2.1 from the start. |

Scopes Tuesday needs: `me:read`, `users:read`, `workspaces:read`, `boards:read`, `boards:write`, `items:read`, `items:write`, `updates:read`, `updates:write`, `tags:read`, `teams:read`.

## 2. API limits that change the sync design

| Limit | Your account (Standard) | Effect |
|---|---|---|
| Complexity per minute | 10M (personal token); **5M reads + 5M writes for app tokens** | Plenty. A full board sync costs about 84k. |
| Requests per minute | 1,335 (from response headers) | Plenty. |
| Concurrent requests | 80 (from response headers) | Parallel chunked sync (17 at once) fits. |
| **Requests per day** | **1,000 on Standard** (docs; marketplace apps are exempt) | **This is the constraint.** Polling one board every 30 s uses 960 calls in 8 hours. |

Not confirmed: whether the daily cap applies per user or to the whole account. Polling 20 boards every 10 s would blow through it in about 15 minutes either way.

Design changes:
1. **One request covers all open boards.** Ask for `boards(ids:[…]) { activity_logs }` in a single call instead of one call per board.
2. **Adaptive polling:** every 15 s while the window is focused, every 2 min when it isn't, and none while the Mac sleeps.
3. **Webhooks through the broker (phase 2):** monday.com notifies the broker, and the broker pushes changes to each open app over a WebSocket. Polling then becomes a backup only.

## 3. Proposed sign-in flow

```
 Tuesday app                     Broker (HTTPS)                    monday.com
     │ 1. make PKCE verifier + state
     │ 2. listen on 127.0.0.1:<random port>
     │ 3. open browser ─────────────────────────────────────────► /oauth2/authorize
     │                                                              (user approves)
     │                            4. /callback?code&state  ◄─────── redirect
     │ 5. 302 to 127.0.0.1:<port>/done?code&state ◄──┘
     │ 6. check state, POST code + verifier ──► /token
     │                                          7. adds secret ──► /oauth_ms/oauth/token
     │ 8. access + refresh token ◄───────────── returns tokens ◄──┘
     │ 9. save both in the macOS Keychain
```

- **The broker stores nothing.** It only adds the secret and forwards the request. Refreshes take the same path (`/refresh`).
- **Hosting:** a Cloudflare Worker (free tier; you already use `cf`). Phase 2 adds a Durable Object for webhook fan-out.
- **What leaks if the broker is hacked:** the client secret, which can be rotated. No user tokens are kept there.
- **Size:** about 150 lines of TypeScript for the Worker and about 300 lines of Rust in the app (loopback listener, PKCE, Keychain, single-flight refresh).

## 4. Option worth one test: app registration per install

monday.com's sign-in config lists a **dynamic registration endpoint** (`/oauth_ms/oauth/register`, the same mechanism MCP clients use). If it lets each Tuesday install register itself, then each install gets its own secret, so no shared secret and possibly no broker for sign-in.

- To test it I'd have to **register a test app on monday.com**, which is an outside action, so I need your OK.
- Even if it works, the broker is still worth having for webhooks (section 2).

## 5. Terms to keep in mind

- monday.com's Developer Terms (dated October 2020) allow apps that "interface" with monday.com for its customers. I found **no ban on alternative clients**.
- Rules that apply to us: don't use the monday.com name or logo in a way that implies endorsement; respect service limits, with no workarounds; show a EULA and privacy policy to users outside your organisation; report security incidents within 24 h.
- One clause forbids using the API "for any other benchmarking or competitive purpose". Today's baseline measured monday.com's own website, not the API, for our own planning. Keep any published speed comparisons off the API.

## 6. Decisions needed

1. Register Tuesday on monday.com as a **public, unlisted app** (Developer Center → create app). Only you can do this, under your account.
2. OK to **test dynamic registration** (creates one test app on monday.com)?
3. OK to build the **broker as a Cloudflare Worker**?
