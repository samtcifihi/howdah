# Playing Arimaa on abstractplay.com

How Howdah talks to [Abstract Play](https://play.abstractplay.com) for
Arimaa only. The code is `crates/howdah-abstractplay` (the HTTP client)
and `app/src-tauri/src/abstractplay.rs` (the app's side). The board is
Howdah's.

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
- Opening a game fetches it and replays the server's steps into a Howdah
  record, then opens that on a board. That board reviews the game. The
  record's `Site` is `play.abstractplay.com` (or the dev host), and its
  `GoldRating` and `SilverRating` tags are the numbers Abstract Play
  shows for the variants being played.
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
  edited from their page, from the Players list, and from a board where
  they are sitting. A game's private note (250 UTF-16 code units) is
  edited on that board.
- **Chat room** opens a dialog for `https://discord.abstractplay.com/`,
  which can be opened or copied.

## What does not, yet

- Moves are not sent back, and a live game is not followed. Clocks on a
  board opened from here are the record's, not a seat at the table.
- Arena color choice is not sent: Abstract Play seats a live table
  itself.

## The server

- Public `POST { query, pars }` goes to the site's `query` route.
  Signed-in calls go to `authQuery` with the Cognito id token.
- Correspondence clocks on the wire are hours (`72` is three days).
  Player time left is milliseconds.
- A game's `state` is replayed step by step and checked against the
  server's board after each ply. A step Howdah does not know fails the
  open rather than showing a position that disagrees.
- Endless Endgame games start from a set position, so the first move is
  numbered `2g`, which is Howdah's rule for a position that is not the
  opening setup.
- Tests use saved responses. Nothing in CI calls Abstract Play.
