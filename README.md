# Lipogram Editor

A minimal GTK4 / libadwaita editor for writing [lipograms](https://en.wikipedia.org/wiki/Lipogram) — texts that avoid one or more letters.

Type the letters to avoid into the **Forbidden** field and every occurrence is underlined in red while the footer keeps a live count. Turn on **Block typing** to stop those characters from ever reaching the page.

## Features

- **Forbidden letters** — comma- or whitespace-separated, case-insensitive, Unicode-aware.
  Invalid characters are highlighted in red and counted live.
- **Block typing** — stops forbidden characters at the keyboard and filters pasted or dropped
  text. If the current document already contains a newly forbidden character, you are asked
  whether to remove it instead of having your text deleted silently.
- **Autosave** — documents with a file are written 2 seconds after you stop typing.
  Untitled documents are saved as a recovery draft, which is offered on the next launch.
- **Atomic saving** — writes to a temporary file and renames it, so a crash or full disk
  cannot truncate your document. Explicit saves keep timestamped backups.
- **Undo / redo**, find with match-case *and* next/previous, font zoom, letter-frequency
  panel, recent files, drag and drop, and a save-on-close prompt.
- **Command-line friendly** — `lipogram_editor file.txt` opens the file, and the app registers
  as a `text/plain` handler.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+N` | New document |
| `Ctrl+O` | Open file |
| `Ctrl+S` | Save |
| `Ctrl+Shift+S` | Save as |
| `Ctrl+F` | Find |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / redo |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |
| `Ctrl+Q` | Quit |

## Build and run

Requires GTK ≥ 4.10, libadwaita ≥ 1.5 and a Rust toolchain.

```sh
cargo run --release
cargo run --release -- path/to/file.txt
```

## Install

```sh
./install.sh            # installs to ~/.local
./install.sh /usr/local # system-wide
```

This installs the binary, the desktop entry and the icon, so the editor appears in your
application menu and can be chosen as a default text editor.

## Files

| Path | Purpose |
| --- | --- |
| `~/.config/lipogram-editor/config.ini` | Window size, forbidden letters, preferences |
| `~/.local/share/lipogram-editor/backups/` | Timestamped backup copies |
| `~/.local/share/lipogram-editor/recovery/draft.txt` | Recovery draft for untitled documents |

Backup retention defaults to 20 copies per file and is configurable under **Preferences**.

## Tests

```sh
cargo test
```

## License

Released under the [MIT License](LICENSE).
