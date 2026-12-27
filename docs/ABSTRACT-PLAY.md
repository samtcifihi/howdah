# Playing Arimaa on abstractplay.com

How Howdah talks to [Abstract Play](https://play.abstractplay.com) for
Arimaa only. The code is `crates/howdah-abstractplay` (the HTTP client),
`app/src-tauri/src/abstractplay.rs` (login and the lobby) and `aplay.rs`
(a seat: polling, sending moves, chat and resign). The board is Howdah's.

## What works

- The **abstractplay.com** sidebar entry, under arimaa.com. Its homepage
  lists your games, open challenges, players seen recently, live tables
  and recently finished games. Players, Watch, Finished games and a
  player's page open under it. Open boards share the lobby's Open boards
  list with everything else.
- Signing in uses Cognito's SRP login (the password is not sent to
  Abstract Play). **Remember password** stores the refresh token in the
  app config directory, obfuscated the same way as an arimaa.com
  password, not encrypted. The password itself is not saved. A checkbox
  on the login screen talks to `play.dev.abstractplay.com` instead;
  that server keeps its own remembered login
  (`abstractplay-dev-login.json`).
- A new game can be an arena table (2+1, 5+3, 15+10, 45+15) or a
  correspondence challenge (the four presets, or `start/increment/max`
  in hours and days). Setup is Default, Endless Endgame or Free. Dicey
  moves can be added. Free setup is never rated and is not offered as a
  live game. Teaching games are not rated. Challenge notes are limited
  to 128 UTF-16 code units, which is what the website's `maxLength`
  counts; extra characters can be typed and are marked.
- Open correspondence challenges, and closed ones aimed at you, can be
  accepted or declined.
- **Play**, on one of your games, sits you at it. You are the human and
  your opponent is remote. A move you commit is sent: `submit_move` for
  correspondence (with the server's move number) and `submit_arena_move`
  for a live table. The game is polled — about once a second while it's
  live, every 15 seconds by post, every 30 once it's over. There is no
  websocket. A move the server refuses stays in the tree as a plan, and
  the reason is shown on the game's panel. Resign and the in-game chat
  use that same panel.
- **Review**, Watch, and opening a finished game still load the record
  and do not send moves. The record's `Site` is `play.abstractplay.com`
  (or the dev host), and its `GoldRating` and `SilverRating` tags are
  the numbers Abstract Play shows for the variants being played.
- Clocks show the time the server last reported, counted down locally.
  Abstract Play's increment is applied on the next poll, not here.
  Dicey moves and a free setup are judged by the server: Howdah may
  offer a move it then refuses. Teaching undo is not a takeback, so
  that button is not shown.
- Ratings come from Abstract Play's daily statistics
  (`https://records.abstractplay.com/_summary-ratings.json`), which the
  production and dev servers share. The number shown is the conservative
  Glicko, `rating − 2×RD`, rounded, with the rounded deviation in
  parentheses (`1432 (53)`). Online players are sorted by that number
  for the default variants. A variant that is never rated is replaced
  by the default of its group, so Free Setup with Dicey moves shows the
  Standard Setup Dicey rating. The file is cached for twelve hours; if
  it cannot be fetched the lists still load, sorted by name.
- A player's private note (2000 UTF-8 bytes, no HTML) can be read and
  edited from their page, from the Players list, and from a board by
  clicking their name (not your own). A game's private note is edited
  under Annotate. The server does not enforce a small size on it, so
  neither does Howdah.
- Chat during a game shows a counter as the line nears 4000 characters
  (UTF-16, which is what the website's `string.length` counts) and marks
  anything past that in red. A longer line is not sent.
- **Chat room** opens a dialog for `https://discord.abstractplay.com/`,
  which can be opened or copied.

## What does not, yet

- Arena color choice is not sent: Abstract Play seats a live table
  itself.
- A game opened with Review or Watch does not follow new moves. Play
  does, for a game you are in.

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
- Tests use saved responses. Nothing in CI calls Abstract Play.
