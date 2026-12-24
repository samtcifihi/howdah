// Which lobby panel is showing, and whether the lobby window is in front.
// The invitation and chat-room voices ask it at the moment of the event:
// they play when the user is on some other panel, or the window isn't focused.
class LobbyAttention {
  selected = 'home';
  focused = false;

  setSelected(id: string) {
    this.selected = id;
  }

  setFocused(focused: boolean) {
    this.focused = focused;
  }

  /** The arimaa.com overview, where an invitation is accepted or declined. */
  attendingInvitations(): boolean {
    return this.focused && this.selected === 'gameroom';
  }

  /** The arimaa.com chat room. */
  attendingChat(): boolean {
    return this.focused && this.selected === 'gameroom:chat';
  }
}

export const lobbyAttention = new LobbyAttention();
