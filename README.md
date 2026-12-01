# Lipogram Editor  

<img width="1894" height="1668" alt="Screenshot From 2026-12-01 08-43-50" src="https://github.com/user-attachments/assets/87440765-b9dd-453c-8646-b78a5cb73ef7" />  

I often write lipograms, but I often found myself slipping up, especially when writing lipograms with multiple letters. So I wrote a prompt, I guess. This was (mostly) `vibecoded` with DeepSeek v4.1 flash & Claude. If you have suggestions, PRs, issues, or anything else for this terrible project, they are welcome. Code is public in case anyone else would find this useful for themselves. "A minimal GTK4 / libadwaita editor for writing [lipograms](https://en.wikipedia.org/wiki/Lipogram) — texts that avoid one or more letters."  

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

## License

Released under the [MIT License](LICENSE).
