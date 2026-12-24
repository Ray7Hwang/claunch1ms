# Security

**Please report security problems privately**, through
[a security advisory](https://github.com/Ray7Hwang/claunch1ms/security/advisories/new),
and not in a public issue. Only the latest release is supported.

Good to know when looking for problems:

- claunch1ms runs with your ordinary rights. Only an item set to run as administrator
  asks Windows for more, and Windows asks you.
- It connects to the network only when you press *Check for updates*: one request to
  GitHub's release page. Updates are never downloaded or installed by themselves.
- The config says what gets run. Whoever can write `config.toml` can change what an icon
  starts: keep the program in a folder that only you can write to.
- To see a double-click on the desktop or the pointer in a corner, it listens to the
  mouse with a low-level hook. It takes the hotkeys with `RegisterHotKey` and has no
  keyboard hook: it cannot see what you type in other programs.
- `claunch1ms.log` stays on your computer. It names programs that could not be opened.
