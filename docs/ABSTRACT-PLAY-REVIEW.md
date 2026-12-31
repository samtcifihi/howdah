# Abstract Play credential audit and screen changes

Reviewed on 2026-12-27 against [the original branch at d026c02](https://github.com/samtcifihi/howdah/tree/d026c0249fd93c6d4f675a6e4fe8e120e465dc29).
This covers the desktop client, its development bridge and AP's published interfaces.
It does not certify the live service, an installed OS keychain or third-party dependencies.

## Credential audit

**2026-12-28 follow-up:** AP's API Gateway response can contain a Lambda
result with its own `statusCode` and a JSON string in `body`. The initial
account confirmation missed that wrapper and rejected valid logins. The
shared HTTP parser now extracts the RPC payload and honors both status
codes before account confirmation or any other operation. The account
ID must still match the Cognito subject.

**2026-12-31 follow-up:** Cognito refused a subsequent password sign-in even
though that account could sign in to AP's website. The app previously used
one generic rejection for password sign-in and token renewal. Errors now
identify the failing Cognito operation and selected known rejection reasons,
without relaying the raw response. The SRP response also preserves the
optional challenge session returned by Cognito as specified by AWS. This
does not establish the cause of the live rejection; a successful live
password sign-in still needs to be checked.

**The most consequential local issue was the remembered login.** The old client
wrote a reversibly obfuscated Cognito refresh token to a configuration file.
Someone able to read a copy could potentially renew the session without the
password until the token expired or was revoked. The requirements explicitly
allow remembering a login with a warning. They do not require keeping a
recoverable secret in an ordinary file.

**OAuth remains an open requirement.** The desktop client uses Cognito's
direct `USER_SRP_AUTH` flow. The password briefly passes through Howdah's
WebView and Tauri IPC to the native SRP library. The remote exchange uses a
password proof. The password is cleared from the form on submission and
server changes. Howdah does not persist the password. Clearing fields and
dropping Rust objects cannot guarantee erasure of memory, OS snapshots or
copies made by a compromised client.

[AP's sign-in screen](https://github.com/AbstractPlay/front/blob/346bab7b74bede6af90bcecbfbf580efbe514e66/src/components/Account/AccountLogin.js)
uses Amplify sign-in. Its [production](https://github.com/AbstractPlay/front/blob/346bab7b74bede6af90bcecbfbf580efbe514e66/src/config/prod.js)
and [dev](https://github.com/AbstractPlay/front/blob/346bab7b74bede6af90bcecbfbf580efbe514e66/src/config/dev.js)
configurations specify web callbacks. AP's [deployment instructions](https://github.com/AbstractPlay/node-backend/blob/e8b5499807c3f109fa2aef0e89359ad1edb69b9a/docs/deployment.md#L190-L198)
mention localhost for local web development. I could not verify a registered
desktop callback for Howdah on either pool. The deployed allowlists are
controlled by AP. Reusing an unrelated callback would be unsafe.

For browser sign-in, AP would need to approve a public client and register a
callback for each environment, then accept the client at its API and socket
authorizers. Use the system browser, authorization code with PKCE (S256),
per-attempt state and nonce, and a strictly matched callback. Keep token
exchange and storage in the native process. No embedded client secret.
Ask AP to enforce a limited set of operations on its side. Changing the
sign-in screen alone cannot narrow an existing AP session's authority.

### Findings and changes

| Area | Finding and response | Remaining exposure |
| --- | --- | --- |
| Remembered login | The desktop app now stores only a refresh token and its account label in Windows Credential Manager, macOS Keychain or Linux Secret Service. New config files hold the login name and storage marker. A failed vault write fails the operation. | An unlocked account or a process with sufficient local access may still recover or use the session. The login name can be an email address. |
| Login and renewal | Require the correct pool, app audience, token type, expiry and subject from a direct Cognito TLS response. Require AP's authenticated profile to match before publishing a login. Check the subject again on renewal. HTTP and socket renewal share one lock. | Howdah checks claim consistency. AP validates signatures. No arbitrary JWT import. Additional Cognito challenges, including MFA, are unsupported. The current refresh flow requires rotation to be off. |
| Server and account changes | Serialize changes, reject stale server selections, require logout to switch servers, isolate remembered entries and clear stale lobby data. An old board cannot change the selected server. Notes are restricted to the board's server in the UI. | Records already open remain visible. Logout cannot recall an operation already sent. |
| Logout and forgetting | Logout invalidates shared credentials, stops the socket and detaches the previous session's boards. It preserves an explicitly remembered login. Forget removes that server's local credential. Forget, replacement and temporary-session logout request per-token revocation when possible. | Removal works offline. Revocation is best effort. AP's app-client settings, network availability and process lifetime affect it. Already issued JWTs may remain usable until expiry. |
| Transport and errors | Only fixed HTTPS and WSS endpoints receive credentials. HTTP redirects are disabled. Authentication failures use predefined messages. The app discards socket error details and filters HTTP responses that echo credentials. The local development bridge only supports public AP browsing. | AP requires the ID token in the WSS connection query and subscription. TLS protects the network path. Endpoint diagnostics, tracing proxies and crash dumps may still expose tokens. Avoid sharing raw traces. |

### Existing installations

For each server with a saved login, **Forget saved login** followed by a fresh
password sign-in is preferable when old files might have been copied. The
legacy warning remains until that entry is removed or replaced. Signing in
with the saved token and **Remember password** checked migrates the token
after successful authentication. Migration cannot invalidate a copy of that
same token. If compromise is suspected, also use account-wide sign-out or
contact AP. A local deletion cannot guarantee revocation.

Check both `abstractplay-login.json` and `abstractplay-dev-login.json` in old
copies of Howdah's config, backups and any old `dev-bridge-config` directories.
The new bridge does not read these files. Avoid sharing them. **The dev
server** in the desktop app remains available independently of the bridge.

### Evidence

- [AWS authentication flows](https://docs.aws.amazon.com/cognito/latest/developerguide/amazon-cognito-user-pools-authentication-flow-methods.html),
  [registered callbacks and PKCE](https://docs.aws.amazon.com/cognito/latest/developerguide/authorization-endpoint.html),
  [ID token claims](https://docs.aws.amazon.com/cognito/latest/developerguide/amazon-cognito-user-pools-using-the-id-token.html),
  [refresh and rotation](https://docs.aws.amazon.com/cognito/latest/developerguide/amazon-cognito-user-pools-using-the-refresh-token.html)
  and [revocation limits](https://docs.aws.amazon.com/cognito/latest/developerguide/token-revocation.html).
- [AP WebSocket identity source](https://github.com/AbstractPlay/node-backend/blob/e8b5499807c3f109fa2aef0e89359ad1edb69b9a/serverless.yml#L1109),
  [ID-token verifier](https://github.com/AbstractPlay/node-backend/blob/e8b5499807c3f109fa2aef0e89359ad1edb69b9a/api/sockets/wsAuthorizer.ts#L78-L115)
  and [authenticated operations](https://github.com/AbstractPlay/node-backend/blob/e8b5499807c3f109fa2aef0e89359ad1edb69b9a/docs/api/auth-queries.md).
- [Keyring platform stores](https://docs.rs/keyring/3.6.3/keyring/),
  [Howdah credential storage](../app/src-tauri/src/abstractplay/saved.rs),
  [login state](../app/src-tauri/src/abstractplay.rs),
  [Cognito](../crates/howdah-abstractplay/src/auth.rs),
  [HTTP](../crates/howdah-abstractplay/src/http.rs) and
  [WebSocket](../crates/howdah-abstractplay/src/socket.rs).

## Requirements additions

The following statements describe the changes to retain. Keep the existing
OAuth requirement open until a supported browser flow is available.

- **Login.** Default to a temporary session. Explain what is stored, the
  risk from an unlocked account, and the difference between logging out
  and forgetting. Provide independent saved accounts and a visible server
  label. Warn on legacy storage. Never save the password or silently fall
  back to a file when the credential store fails.
- **Navigation.** Use Howdah's standard header, refresh and close controls,
  responsive cards, counts, Gold and Silver markers and player links.
  Name profile tabs after the player. Keep profiles separate by server.
- **Homepage.** Put live games first. Highlight invitations and whose turn
  it is. Show player ratings, variant, move count, remaining clocks when
  supplied, and the terms and note of each offer. Separate waiting tables
  from games underway and remove duplicate listings within each group.
- **Challenges and Arena.** Open New game with the chosen opponent from
  Online, Players or a profile. Suggest recent users and players in the
  previous year's Arimaa archive. Support exact offline names. Preserve
  custom clock editing. Ignore notes for live games. Let users accept
  standing offers, accept or decline direct invitations, withdraw their
  own offers, join, leave or cancel a table and toggle readiness. Recheck
  the offer before accepting and reject rated Free setup.
- **Players.** Filter online players and search the directory, including
  offline players. An exact unique name opens its profile. Provide direct
  invitations and a private note editor. Disable editing until the note
  loads successfully.
- **Watch and boards.** Filter live and correspondence games by either
  player. Watch follows new moves as a spectator even when the account
  owns a seat. Play uses the account's seat. Review opens a static copy.
  Keep private board notes on the matching server.
- **Finished games.** Merge recent results with the on-demand completed
  Arimaa archive by game id. Show results, end reasons, move counts,
  variants and ISO dates. Search by player or open a record by id. Load
  older rows in batches of 25. Keep available rows on a failed reload and
  provide a retry.
- **Profiles.** Show country and recent activity when supplied, default
  rating, wins, losses, draws, games by side, active games, invitations
  and notes. Filter history by opponent, result and variant. Label totals
  as recent or archived because AP may omit short games from the archive.
- **Ratings.** Use AP's default for a missing player or variant pool when
  daily Arimaa data is available. Display `500 (350)` from a
  [starting rating of 1200 with deviation 350](https://github.com/AbstractPlay/node-backend/blob/e8b5499807c3f109fa2aef0e89359ad1edb69b9a/lib/batchRatings.ts).
  If the download fails, indicate that ratings are unavailable. Preserve
  the rated pool for the other variants when replacing Free with Default.

AP supplies the current rating snapshot. The profile does not infer a
historical rating curve from today's ratings. The server controls Arena
color assignment. See [the implementation notes](ABSTRACT-PLAY.md) for board
and timing behavior.

## Verification scope

The automated tests use local fixtures, a mock credential store and intercepted
AP commands in Chromium. They exercise server separation, legacy removal,
token handling, logout, dashboard parsing, ratings, invitations, spectator
intent, private notes, archive search and filters. No real credentials were
entered, no challenges were sent and no games were changed on AP. A release
check should still cover the native keychain on each target OS, real Cognito
renewal and logout, and two-client Arena and correspondence play on AP dev.
