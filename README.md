# chatbot-ui

An egui UI library for browsing chat sessions, rendering messages, and composing
prompts. The host application implements the session, model, workspace, and UI
action traits exposed by this crate. This repository does not define a desktop
binary or own provider credentials and persistence.

## Layout and build

Cargo fetches the public Markdown Commons renderer at the Git revision pinned
in `Cargo.toml` and `Cargo.lock`. The transcript renderer uses `MarkdownFence`,
`map_markdown_prose` and `render_wrapped_code`.

```bash
cargo build --release --locked
cargo test --release --locked
```

Assistant markdown is delegated to the shared renderer. Message-list
virtualization, selectable text, copy actions, and hover/link behavior are
implemented in `src/message_list.rs` and `src/message.rs`. See
[architecture](docs/architecture.md) for the rendering boundary.

The `test-support` feature exposes host integration fixtures and counters.
With Dafny 4.11.0, run `tools/verify-pagination.sh` to compare the checked-in
Rust pager to its source proof.

## Table links

Reference-style links inside egui table cells currently retain their source text;
use inline links for clickable links in table cells.

## License

First-party UI code is licensed under [0BSD](LICENSE). The public Markdown
Commons repository carries its ISC license and third-party notices.
[Markdown Commons](https://github.com/mjgil-chatbot/the-markdown-commons)
