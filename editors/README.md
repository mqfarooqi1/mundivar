# Editor support

Two pieces, usable separately:

- **Highlighting**: a TextMate grammar in
  [`vscode/syntaxes/mundivar.tmLanguage.json`](vscode/syntaxes/mundivar.tmLanguage.json)
  (scope `source.mundivar`, files `*.mdv`). A test checks that it highlights
  every reserved and contextual keyword.
- **Language server**: `mundivar lsp`, on standard input and output. It
  reports parse errors and `mundivar check` warnings as you type, shows on
  hover how a name is defined in each world (or a function's inferred units
  and effects, with the comment above it), jumps to definitions, lists
  worlds, definitions and functions as an outline, formats with
  `mundivar fmt`, and offers the fixes `mundivar check` finds as quick fixes.
  Hover on a definition also shows the value it takes at the top level and
  in each world. To get it, the server runs the document with file reading
  and writing turned off and a limit of 2,000,000 steps, discarding its
  output; a value that needs a file, or does not finish, is left out.

Build `mundivar` first (`cargo build --release`) and put the binary on your
`PATH`, or point the editor at it directly.

## VS Code

The folder `vscode/` is a complete extension. It has not been published to
the Marketplace. To use it from this repository:

```
cd editors/vscode
npm install
```

then run **Developer: Install Extension from Location...** and pick the
`editors/vscode` folder. Highlighting works without `npm install`; the
language server needs the `vscode-languageclient` package it installs. Set
`mundivar.serverPath` if `mundivar` is not on your `PATH`.

The grammar and the server are tested in this repository; the extension
wrapper itself has not yet been run inside VS Code by the project.

## Neovim (0.11 or later)

```lua
vim.filetype.add({ extension = { mdv = "mundivar" } })
vim.lsp.config("mundivar", { cmd = { "mundivar", "lsp" }, filetypes = { "mundivar" } })
vim.lsp.enable("mundivar")
```

## Helix

In `languages.toml`:

```toml
[language-server.mundivar]
command = "mundivar"
args = ["lsp"]

[[language]]
name = "mundivar"
scope = "source.mundivar"
file-types = ["mdv"]
comment-token = "#"
indent = { tab-width = 4, unit = "    " }
language-servers = ["mundivar"]
```

## Any other editor

Start `mundivar lsp` (an editor that passes `--stdio` is fine) and speak the
Language Server Protocol with full document sync.
