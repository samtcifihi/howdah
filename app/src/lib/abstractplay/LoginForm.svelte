<script lang="ts">
  // Sign in to Abstract Play. A saved login fills the username; the
  // password field then says the refresh token is saved. The password
  // itself is not stored.
  import { abstractplay } from './store.svelte';

  let username = $state('');
  let password = $state('');
  let remember = $state(false);
  let seen = '';
  const usesSaved = $derived(
    abstractplay.savedUser != null && username.trim() === abstractplay.savedUser && password === '',
  );

  // A different server, or a different remembered name, replaces what was typed.
  $effect(() => {
    const dev = abstractplay.dev;
    const saved = abstractplay.savedUser;
    const key = `${dev}:${saved ?? ''}`;
    if (key === seen) return;
    seen = key;
    username = saved ?? '';
    remember = false;
    password = '';
  });

  function login(e: SubmitEvent) {
    e.preventDefault();
    if (abstractplay.busy) return;
    void abstractplay.login(username, password, remember);
    password = '';
  }
</script>

<form class="card login" onsubmit={login} aria-labelledby="ap-login-title">
  <h2 id="ap-login-title">Log in to Abstract Play</h2>
  <p class="hint">Playing and accepting challenges need an Abstract Play account. The lists below do not.</p>
  <label for="ap-user">Username or email</label>
  <!-- svelte-ignore a11y_autofocus -->
  <input id="ap-user" bind:value={username} autocomplete="username" autofocus={!username} />
  <label for="ap-password">Password</label>
  <!-- svelte-ignore a11y_autofocus -->
  <input
    id="ap-password"
    type="password"
    bind:value={password}
    autocomplete="current-password"
    autofocus={!!username}
    placeholder={usesSaved ? 'Saved login' : ''}
  />
  <label class="check">
    <input type="checkbox" bind:checked={remember} disabled={abstractplay.busy} />
    Remember password
  </label>
  <p class="hint small">
    Howdah never saves your password. Remembering saves your username or email in settings and a refresh token in the
    system credential store. Anyone using your unlocked account can sign back in. Log out ends the session. Forget saved
    login removes the saved credentials for this server.
    {#if abstractplay.savedUser && !remember}
      A temporary login leaves the saved account unchanged.
    {/if}
  </p>
  {#if abstractplay.legacy}<p class="error">
      An older version stored this token in a readable file. Select Remember password and log in to move it to the
      system store or forget it below.
    </p>{/if}
  {#if abstractplay.savedUser}
    <button type="button" class="subtle" disabled={abstractplay.busy} onclick={() => abstractplay.forget()}
      >Forget saved login</button
    >
  {/if}
  {#if abstractplay.error}<p class="error" role="alert">{abstractplay.error}</p>{/if}
  <button class="primary" type="submit" disabled={abstractplay.busy || !username.trim() || (!password && !usesSaved)}>
    {abstractplay.busy ? 'Logging in…' : 'Log in'}
  </button>
  <label class="check">
    <input
      type="checkbox"
      checked={abstractplay.dev}
      disabled={abstractplay.busy}
      onchange={(e) => void abstractplay.setDev(e.currentTarget.checked)}
    />
    The dev server
  </label>
  <p class="hint small">Saved logins are separate for the two servers.</p>
</form>

<style>
  .login {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: min(440px, 100%);
    margin: 0 auto 16px;
    padding: 22px 24px;
  }
  h2 {
    margin: 0;
    font-size: 17px;
  }
  .hint {
    margin-bottom: 8px;
  }
  .small {
    margin: 4px 0 6px;
  }
  label:not(.check) {
    font-size: 13px;
    margin-top: 4px;
  }
  .check {
    margin-top: 6px;
  }
  .error {
    color: var(--warn);
    font-size: 13px;
  }
  button {
    align-self: flex-end;
    padding: 6px 18px;
  }
</style>
