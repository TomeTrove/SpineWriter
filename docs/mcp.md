# Letting an AI assistant work on a book (MCP)

SpineWriter can run a [Model Context Protocol](https://modelcontextprotocol.io)
server. An assistant that speaks MCP can then read the open book, change its
chapters, metadata and files, write scripts, run them, and save the book. The
assistant works in the same app you are looking at, so you see each change as
it happens.

## Turning it on

The server is **off by default**. Open **Settings > MCP server** and choose
**Turn on**. The page then shows the address (`http://127.0.0.1:7842/mcp`,
or another port if that one is busy), the token, and buttons to copy the setup
command and the token.

The setting is kept for next time, so the server starts with SpineWriter. The
status bar shows `MCP :port` while it runs.

- **New token** makes a new token and restarts the server. Clients using the
  old token stop working until they are given the new one.
- The address and token are written to `mcp.txt` in SpineWriter's settings
  folder (`%APPDATA%\SpineWriter` on Windows). That file is readable only by
  your account on Linux and macOS.

## Connecting a client

**Claude Code** connects over HTTP. Copy the setup command from the settings page,
or run it yourself, substituting your address and token:

```
claude mcp add --transport http spinewriter http://127.0.0.1:7842/mcp --header "Authorization: Bearer YOUR_TOKEN"
```

**Clients that start a program** (Claude Desktop, for one) use the bridge
`spinewriter-mcp`, which ships beside SpineWriter. It reads the address and
token from `mcp.txt`, so the client needs only the program's path:

```json
{
  "mcpServers": {
    "spinewriter": {
      "command": "C:\\Program Files\\SpineWriter\\spinewriter-mcp.exe"
    }
  }
}
```

Use the path where `spinewriter-mcp` is installed on your system. The bridge
must be able to reach the app, so SpineWriter has to be running with the server
on. If it is not, the client shows a message saying so.

## What an assistant can do

Paths are relative to the book's `OEBPS` folder, as the explorer shows them,
for example `text/chapter-1.xhtml`.

| Group | Tools |
|---|---|
| Read the book | `get_book`, `list_files`, `read_file`, `get_blocks`, `get_metadata`, `get_output` |
| Change the book | `write_file`, `create_file`, `copy_file`, `move_file`, `delete_file`, `move_chapter`, `set_block_text`, `insert_block`, `delete_block`, `replace_text`, `replace_regex`, `set_metadata` |
| Scripts | `scripting_reference`, `list_scripts`, `read_script`, `write_script`, `check_script`, `run_script`, `stop_script` |
| The file | `save_book`, `open_book`, `new_book`, `validate_book` |

- `scripting_reference` returns the scripting guide (`docs/scripting.md`). An
  assistant should read it before it writes a script.
- `run_script` runs a script from the scripts folder by name, or source given
  directly. It waits up to `timeout_s` seconds (default 60) and returns the
  output and any error with its line number. A longer script is reported as
  `running`; use `get_output` to follow it and `stop_script` to stop it.
- The changes an assistant makes show in the open tabs as they happen, and each
  is logged in the Output panel prefixed `MCP:`.

## Saving

The assistant's changes are **not saved** until something saves them. `save_book`
saves the book to its own file, or to a path you give it. It replaces another
existing file only when told to. Changes you have not saved yourself are never
lost silently: `open_book` and `new_book` refuse to replace a book with unsaved
changes unless the assistant is told to discard them.

## Safety

- The server listens only on `127.0.0.1`. It is not reachable from other machines.
- Every request needs the token in an `Authorization: Bearer` header. Requests
  with a `Host` other than localhost, or an `Origin` from a web page, are
  refused, so a web page open in your browser cannot use the server.
- Scripts run in the same restricted engine as before: they cannot read or
  write files on disk, use the network or start programs. An assistant can
  therefore reach files on disk only through `open_book` and `save_book`, and
  those take any `.epub` path your account can use. Turn the server off when you
  are not using it.
- While a script runs, the assistant's changes to the book are refused, so two
  writers never change the book at once.

## Chat in the app

The Chat rail tab is a conversation with Claude inside SpineWriter. It runs the
Claude Code CLI, so you need Claude Code installed and signed in to your Claude
account. Run `claude` once in a terminal to sign in.

- Chat starts the MCP server if it is off, so the chat can reach the open book.
  The setting itself does not change.
- The model is chosen in the Chat sidebar: Default, Sonnet, Opus or Haiku.
- The assistant has the book tools only. It has no shell, no file access and no
  web access, and it cannot run anything but the book tools.
- Changes show in the open tabs and in the book's unsaved marker, as they do for
  any other client. Chat does not save the book.
- Stop ends the reply in progress. The next message continues the same
  conversation. New chat starts over.
- The chat's connection file, `chat-mcp.json`, is in the settings folder and holds
  the token. On Windows it is not restricted to your account; keep the folder
  private.
