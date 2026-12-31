# Playing Arimaa on abstractplay.com

How Howdah talks to [Abstract Play](https://play.abstractplay.com) for
Arimaa only. The code is `crates/howdah-abstractplay` (the HTTP client),
`app/src-tauri/src/abstractplay.rs` (login and the lobby) and `aplay.rs`
(a seat: the socket, sending moves, chat and resign). The board is Howdah's.

## What works

- The **abstractplay.com** sidebar entry, under arimaa.com. Its homepage
  lists your games, open challenges, players seen recently, live tables
  and recently finished games. Players, Watch, Finished games and a
  player's page open under it. Open boards share the lobby's Open boards
  list with everything else.
- Sign in from the desktop app. A temporary login leaves saved accounts intact. **Remember password** saves a Cognito
  refresh token in the OS credential store. The username or email stays
  in the app's config directory. Production and **The dev server** have
  separate entries. **Log out** ends the current session and preserves
  any remembered login. **Forget saved login** removes it on the selected
  server. The login form flags old, obfuscated files until migrated or
  forgotten. See the [credential audit and UI changes](ABSTRACT-PLAY-REVIEW.md)
  for the remaining OAuth requirement and migration guidance.
- A new game can be an arena table (2+1, 5+3, 15+10, 45+15) or a
  correspondence challenge (the four presets, or `start/increment/max`
  in hours and days). Setup is Default, Endless Endgame or Free. Dicey
  moves can be added. Free setup is never rated and is not offered as a
  live game. Teaching games are not rated. Challenge notes are limited
  to 128 UTF-16 code units, which is what the website's `maxLength`
  counts; extra characters can be typed and are marked.
- Accept a standing correspondence challenge, accept or decline an
  invitation, or cancel your own challenge. Join a waiting Arena table
  or an invitation, change readiness, and leave or cancel before launch.
- **Players** includes offline search, invitations and private notes.
  **Finished games** searches the Arimaa archive by player and opens
  records by id. A player's page shows the default rating, results and
  seat counts, current games and a filterable game history.
- **Play**, on one of your games, sits you at it. You are the human and
  your opponent is remote. A move you commit is sent: `submit_move` for
  correspondence (with the server's move number) and `submit_arena_move`
  for a live table. One websocket per login says when a game changed;
  the move itself still arrives by `get_game`. While that socket is up
  the board asks again about every half minute in a live game, every
  three minutes by post, and about every two minutes once the game is
  over. If it drops, a live game asks every few seconds and a postal
  game about every twenty seconds. Reconnecting a live game spends a
  budget under Abstract Play's connect caps (6 a minute, 30 an hour,
  80 a day) so the website on the same address still has room; with
  nothing live, a failed connect waits instead of trying again at once.
  Presence and table watches refresh every three minutes, leaving two
  minutes before a table expires. The connection reopens before
  the two-hour limit. An arena table is watched even with no board
  open, so the server does not abandon it (five minutes with no
  watcher). Both seats have to say the board is up before an arena
  clock starts; Howdah sends that once the board is open and until the
  first move, and takes it back if the board closes before then. A move
  the server refuses stays in the tree as a plan, and the reason is
  shown on the game's panel. Resign and the in-game chat use that same
  panel.
- **Watch** follows the game as a spectator, even for a player seated in
  that game. Spectators cannot send moves, ready the board, resign or
  post chat. A signed-out spectator follows public updates by polling.
  **Review** on the Watch tab and opening a finished game load a static record. The record's
  `Site` is `play.abstractplay.com` or the dev host. Its `GoldRating` and
  `SilverRating` tags use the pool for the variants being played.
- Clocks show the time the server last reported, counted down locally.
  Abstract Play's increment is applied on the next poll, not here.
  The move list uses elapsed time between AP timestamps. This includes
  vacation time and can differ from the amount charged to the clock.
  Correspondence boards can close without a warning.
- Free setup uses a piece selector and an Erase option. Click squares
  to place pieces. Traps activate after Silver submits the setup.
  Dicey moves use the current roll as the step limit. The first turn
  of a regular Endless Endgame allows two steps. The server still
  checks submitted moves. Teaching undo has no takeback button.
- The local database stores Free setups using all 64 squares. Older
  builds cannot read those games. Ordinary games keep their existing
  format. Standard opening statistics skip Free games.
- Ratings come from Abstract Play's daily statistics
  (`https://records.abstractplay.com/_summary-ratings.json`), which the
  production and dev servers share. The rows are `ratings.highest` in
  that file. The number shown is the conservative Glicko,
  `rating − 2×RD`, rounded, with the rounded deviation in
  parentheses (`1432 (53)`). Online players are sorted by that number
  for the default variants. A player who is not online gets the same
  number, on the Players list and on their page. A variant that is
  never rated is replaced by the default of its group, so Free Setup
  with Dicey moves shows the Standard Setup Dicey rating. A player
  missing from an otherwise available pool gets AP's initial display
  of `500 (350)` from 1200 minus twice 350. The file is
  cached for twelve hours; if it cannot be fetched the lists still
  load, sorted by name.
- A player's private note (2000 UTF-8 bytes, no HTML) can be read and
  edited from their page, from the Players list, and from a board by
  clicking their name (not your own). A game's private note is edited
  under Annotate. The server does not enforce a small size on it, so
  neither does Howdah.
- Chat during a game shows a counter as the line nears 4000 characters
  (UTF-16, which is what the website's `string.length` counts) and marks
  anything past that in red. A longer line is not sent.
- **Discord** opens a dialog for `https://discord.abstractplay.com/`,
  which can be opened or copied.

## What does not, yet

- Arena color choice is not sent: Abstract Play seats a live table
  itself.
- The requested browser OAuth flow needs an AP-approved desktop client
  and callback. Desktop login currently uses Cognito's direct SRP flow.
  Extra sign-in steps such as MFA challenges are unsupported.

## The server

- Public `POST { query, pars }` goes to the site's `query` route.
  Signed-in calls go to `authQuery` with the Cognito id token.
- Correspondence clocks on the wire are hours (`72` is three days).
  Player time left is milliseconds.
- A game's `state` is replayed step by step and checked against the
  server's board after each ply. A step Howdah does not know fails the
  open rather than showing a position that disagrees.
- A setup is sent with commas (`Ee2,Md2`). Steps are Lightvector tokens;
  a capture token (`Rc3x`) is left off, because the server applies the
  traps. `moveNumber` is how many frames the stack had before the move.
  "Move number mismatch" and "not your turn" are tried again. Any other
  refusal is shown, and the move stays in the tree.
- Endless Endgame games start from a set position, so the first move is
  numbered `2g`, which is Howdah's rule for a position that is not the
  opening setup.
- The websocket (`wss://`, the same hosts the website uses) does not
  carry moves. A `game`, `chat`, `arena_sync`, `arena_launch` or
  `arena_table` message for Arimaa is a reason to call `get_game`
  again. `watchGames` is what keeps an arena table from being abandoned.
  The id token is refreshed in memory when it is close to expiry; the
  native credential store keeps the refresh token only when requested.
- Tests use saved responses. Nothing in CI calls Abstract Play.
