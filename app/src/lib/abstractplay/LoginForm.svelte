<script lang="ts">
  // Sign in to Abstract Play. A saved login fills the username; the
  // password field then says the refresh token is saved. The password
  // itself is not stored.
  import { abstractplay } from './store.svelte';

  const savedName = (key: string) => {
    try {
      return localStorage.getItem(key) ?? '';
    } catch {
      return '';
    }
  };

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
    username = saved ?? savedName(dev ? 'abstractplay.dev.username' : 'abstractplay.username');
    remember = saved != null;
    password = '';
  });

  function login(e: SubmitEvent) {
    e.preventDefault();
    void abstractplay.login(username, password, remember).then(() => (password = ''));
  }
</script>

<form class="card login" onsubmit={login} aria-labelledby="ap-login-title">
  <h2 id="ap-login-title">Log in to Abstract Play</h2>
  <p class="hint">Playing and accepting challenges need an Abstract Play account. The lists below do not.</p>
  <label class="check">
    <input
      type="checkbox"
      checked={abstractplay.dev}
      disabled={abstractplay.busy}
      onchange={(e) => void abstractplay.setDev(e.currentTarget.checked)}
    />
    The dev server
  </label>
  <p class="hint small">play.dev.abstractplay.com. A remembered login here is kept apart from the main server.</p>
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
    <input type="checkbox" bind:checked={remember} />
    Remember password
  </label>
  <p class="hint small">
    The password is not sent to Abstract Play and is not saved. Sign-in uses Cognito's password proof.
    {#if remember}
      What is saved is a refresh token, obfuscated rather than encrypted: anyone who can read your files could stay
      signed in until it expires.
    {:else}
      Nothing is saved{abstractplay.savedUser ? ', and logging in forgets the saved login' : ''}.
    {/if}
  </p>
  {#if abstractplay.error}<p class="error" role="alert">{abstractplay.error}</p>{/if}
  <button class="primary" type="submit" disabled={abstractplay.busy || !username.trim() || (!password && !usesSaved)}>
    {abstractplay.busy ? 'Logging in…' : 'Log in'}
  </button>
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
  button {
    align-self: flex-end;
    padding: 6px 18px;
  }
</style>
