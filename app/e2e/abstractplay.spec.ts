import { test, expect, type Page } from '@playwright/test';
import type { AbstractPlayLobby } from '../src/lib/bindings/AbstractPlayLobby';
import { closeAllSessions, openGamePage } from './helpers';

const ada = { lastSeenMs: null, id: 'a', name: 'Ada', recent: true, country: 'Canada', rating: 1260, rd: 73 };
const bob = { ...ada, id: 'b', name: 'Bob', rating: 1142 };
const carol = { ...ada, id: 'c', name: 'Carol', recent: false, rating: 500, rd: 350 };
const matchup = {
  gold: 'Ada',
  goldId: 'a',
  silver: 'Bob',
  silverId: 'b',
  goldRating: '1260 (73)',
  silverRating: '1142 (73)',
  moves: 19,
  variants: 'Standard',
};
const game = {
  ...matchup,
  id: 'postal',
  goldToMove: true,
  goldMs: 86400000,
  silverMs: 172800000,
  goldClock: '1d',
  silverClock: '2d',
  live: false,
};
const finished = { live: false, ...matchup, id: 'recent', result: '1-0', end: 'Goal', endedMs: Date.now() };
const older = {
  ...finished,
  id: 'older',
  goldId: 'c',
  gold: 'Carol',
  result: '0-1',
  endedMs: Date.now() - 86400000 * 32,
};
const invitation = {
  id: 'direct',
  challenger: 'Bob',
  challengerId: 'b',
  opponent: 'Ada',
  opponentId: 'a',
  variants: 'Standard',
  rated: true,
  standing: false,
  duration: 0,
  notes: 'How about another game?',
  seating: 'Random colors',
  clock: '3d/2d/7d',
  hard: true,
  teaching: false,
  noExplore: false,
};
const lobby: AbstractPlayLobby = {
  mine: [game],
  myChallenges: [invitation],
  challenges: [{ ...invitation, id: 'open', opponent: null, opponentId: null, standing: true, notes: '' }],
  current: [game, { ...game, id: 'arena', goldId: 'c', gold: 'Carol', live: true }],
  tables: [
    {
      id: 'table',
      hostId: 'b',
      seats: ['b'],
      inviteId: null,
      open: true,
      variants: 'Standard',
      ready: null,
      players: ['Bob'],
      status: 'waiting',
      timeControl: '5+3 (Blitz)',
    },
  ],
  online: [ada, bob],
  suggestions: [ada, bob, carol],
  recent: [finished],
  ratingsKnown: true,
};

function home(page: Page) {
  return page.getByRole('button', { name: /^abstractplay\.com(, not logged in)?$/ });
}
async function open(page: Page, signedIn = true) {
  await closeAllSessions(page);
  let status = {
    username: signedIn ? 'Ada' : null,
    userId: signedIn ? 'a' : null,
    dev: false,
    savedUsername: signedIn ? null : 'Production',
    legacy: !signedIn,
    canRemember: true,
    discordUrl: 'https://discord.abstractplay.com/',
  };
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  await page.route('**/bridge/invoke/abstractplay_*', async (route) => {
    const cmd = route.request().url().split('abstractplay_').pop()!;
    const args = route.request().postDataJSON();
    calls.push({ cmd, args });
    if (cmd === 'use_dev') status = { ...status, dev: args.dev, legacy: false, savedUsername: 'Developer' };
    if (cmd === 'forget') status = { ...status, savedUsername: null, legacy: false };
    if (cmd === 'login' || cmd === 'play')
      return route.fulfill({ status: 400, json: { kind: 'state', message: 'Offline fixture', line: null } });
    const responses: Record<string, unknown> = {
      status,
      use_dev: status,
      forget: status,
      lobby,
      archive: [finished, older],
      player_note: 'Private text',
    };
    await route.fulfill({ json: responses[cmd] ?? null });
  });
  await page.goto('/');
  await home(page).click();
  await expect(page.getByText('Recently finished', { exact: true })).toBeVisible();
  return calls;
}

test('AP home actions, invitations and spectator mode', async ({ page }) => {
  const calls = await open(page);
  await expect(page.getByText('Your move')).toBeVisible();
  await page.setViewportSize({ width: 820, height: 750 });
  await expect(page.getByRole('region', { name: 'Open games 2' })).toBeVisible();
  await expect(page.locator('main')).toHaveCount(1);
  expect(await page.locator('main').evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await page.setViewportSize({ width: 1180, height: 800 });
  const mine = page.getByRole('region', { name: 'Your games' });
  await expect(mine.getByText('Review')).toHaveCount(0);
  await page.getByRole('button', { name: 'Discord', exact: true }).click();
  const discord = page.getByRole('dialog', { name: 'Abstract Play Discord' });
  await expect(discord).toContainText('https://discord.abstractplay.com/');
  await expect(discord.getByText('Copy Link')).toBeVisible();
  await discord.getByText('Cancel').click();
  await mine.getByText('Accept').click();
  await expect
    .poll(() => calls.find((c) => c.cmd === 'respond')?.args)
    .toEqual({ id: 'direct', standing: false, accept: true });
  await page.getByText('Join', { exact: true }).click();
  await expect
    .poll(() => calls.find((c) => c.cmd === 'lobby_action')?.args)
    .toMatchObject({ id: 'table', action: 'join' });
  await page.getByText('Live and postal games').click();
  await page.getByLabel('Filter games by player').fill('Ada');
  await expect(page.getByText('No matching games.')).toBeVisible();
  await page.getByRole('button', { name: 'Watch', exact: true }).click();
  await expect.poll(() => calls.find((c) => c.cmd === 'play')?.args).toMatchObject({ id: 'postal', watchOnly: true });
});
test('AP player search, notes, direct challenge and archive filters', async ({ page }) => {
  const calls = await open(page);
  await page.getByText('Players', { exact: true }).click();
  await page.getByRole('button', { name: 'Note on Bob' }).click();
  const note = page.getByLabel('Private note about Bob');
  await expect(note).toHaveValue('Private text');
  await note.fill('Changed');
  await page.getByText('Save note').click();
  await expect
    .poll(() => calls.find((c) => c.cmd === 'set_player_note')?.args)
    .toEqual({ dev: false, userId: 'a', subjectId: 'b', note: 'Changed' });
  await page.getByRole('dialog').getByText('Close').click();
  await page.getByRole('textbox', { name: 'Find a player' }).fill('car');
  await page.getByText('Search', { exact: true }).click();
  await page.getByRole('button', { name: 'Invite Carol' }).click();
  await expect(page.getByLabel('Opponent', { exact: true })).toHaveValue('Carol');
  await page.getByLabel('Notes', { exact: true }).fill('a'.repeat(129));
  await expect(page.getByText('Send challenge')).toBeDisabled();
  const clock = page.getByLabel('Correspondence clock, start/increment/max');
  await page.getByLabel('Notes', { exact: true }).fill('A friendly game');
  await clock.fill('invalid');
  await expect(page.getByText('Send challenge')).toBeDisabled();
  await clock.fill('3d/1d/4d');
  await expect(page.getByLabel('Time control', { exact: true })).toHaveValue('custom');
  const preset = page.getByLabel('Time control', { exact: true });
  await preset.selectOption('fast');
  await preset.selectOption('custom');
  await expect(clock).toHaveValue('3d/1d/4d');
  await page.getByText('Free', { exact: true }).click();
  await expect(page.getByLabel('Rated', { exact: true })).not.toBeChecked();
  await page.getByText('Send challenge').click();
  await expect
    .poll(() => calls.find((c) => c.cmd === 'challenge')?.args.draft)
    .toMatchObject({ opponentId: 'c', setup: 'free', rated: false, preset: 'custom' });
  await page.getByRole('textbox', { name: 'Find a player' }).fill('Carol');
  await page.getByText('Search', { exact: true }).click();
  await expect(page.getByRole('region', { name: 'Player profile' })).toContainText('500 (350)');
  await page.getByLabel('Result', { exact: true }).selectOption('Loss');
  await expect(page.getByTitle('Open game older')).toBeVisible();
  await home(page).click();
  await page.getByText("More, and a player's games").click();
  await page.getByLabel('Filter finished games by player').fill('Carol');
  await page.getByText('Search', { exact: true }).click();
  await expect(page.getByTitle('Open game older')).toBeVisible();
  await expect(page.getByTitle('Open game recent')).toHaveCount(0);
});
test('AP keeps saved accounts separate and clears the password on switch and failure', async ({ page }) => {
  const calls = await open(page, false);
  const username = page.getByLabel('Username or email');
  const password = page.getByLabel('Password', { exact: true });
  await expect(username).toHaveValue('Production');
  await expect(page.getByLabel('Remember password')).not.toBeChecked();
  await expect(page.getByText('play.abstractplay.com', { exact: true })).toBeVisible();
  await expect(page.getByText(/An older version/)).toBeVisible();
  await password.fill('fake secret');
  await page.getByLabel('The dev server').check();
  await expect(username).toHaveValue('Developer');
  await expect(page.getByText('play.dev.abstractplay.com', { exact: true })).toBeVisible();
  await expect(password).toHaveValue('');
  await page.getByRole('button', { name: 'Forget saved login' }).click();
  await expect(username).toHaveValue('');
  expect(calls.find((c) => c.cmd === 'forget')?.args).toEqual({ dev: true });
  await username.fill('dev-user');
  await password.fill('test-only');
  await page.getByRole('button', { name: 'Log in', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Offline fixture');
  await expect(password).toHaveValue('');
  expect(calls.find((c) => c.cmd === 'login')?.args).toMatchObject({ remember: false, dev: true });
  expect(await page.evaluate(() => JSON.stringify(localStorage))).not.toContain('test-only');
});

test('AP Free setup lets both sides place pieces away from the home rows', async ({ page }) => {
  await openGamePage(page);
  await page.evaluate(async () => {
    const a = window.__arimaa!;
    await a.api.loadGame('[Site "play.abstractplay.com"]\n[Variant "Free"]\n');
    await a.idle();
  });
  const piece = page.getByLabel('Free setup piece');
  const place = async (square: string) => {
    const { x, y } = await page.evaluate((s) => window.__arimaa!.squareCenter(s), square);
    await page.mouse.click(x, y);
  };
  await piece.selectOption('dog');
  await place('d5');
  await expect(page.getByRole('img', { name: 'gold dog d5' })).toBeVisible();
  await piece.selectOption({ label: 'Erase' });
  await place('d5');
  await expect(page.getByRole('img', { name: 'gold dog d5' })).toHaveCount(0);
  await piece.selectOption('rabbit');
  await place('a4');
  await expect(page.getByRole('img', { name: 'gold rabbit a4' })).toBeVisible();
  await page.getByRole('button', { name: 'Confirm setup' }).click();
  await expect(page.getByText('Silver setup', { exact: true })).toBeVisible();
  await place('h5');
  await expect(page.getByRole('img', { name: 'silver rabbit h5' })).toBeVisible();
  await page.getByRole('button', { name: 'Confirm setup' }).click();
  await expect(piece).toHaveCount(0);
});
