# Contributing

Bug reports, ideas, translations and code are all welcome, in English, 繁體中文 or
简体中文. For anything bigger than a fix, please open an issue first, so that nobody
works for nothing.

## Building

You need Windows 10 or 11, the [stable Rust toolchain](https://rustup.rs) and the
*Desktop development with C++* workload of the Visual Studio Build Tools.

```sh
cargo build --release          # target/release/claunch1ms.exe
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
```

`claunch1ms.exe --quit` ends the running one, so that its file can be replaced.

## What to keep in mind

- **Few features, done well.** Submenus, skins and plugins are left out on purpose.
- **The mouse hook must never wait.** As long as it has not answered, the pointer
  stands still. It compares a few numbers; the rest happens on another thread.
- **The background program stays small.** Whatever loads other people's code, such as
  the shell's icon and menu extensions, runs in a helper process that ends.
- **It costs nothing while nothing happens.** Only the guard wakes up, once a minute.
- **Text comes in three languages**, in `claunch1ms-core/src/i18n.rs`: English,
  Traditional Chinese as written in Taiwan, Simplified Chinese. If you cannot write one
  of them, leave the English text there and say so.
- Comments say *why*. Every `unsafe` block says why it is sound, and all of them are in
  `claunch1ms-win`.

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) has the picture. By contributing you agree
that your work is released under the [MIT License](LICENSE).
