// Starts `mundivar lsp` for .mdv files. Highlighting works without it.
const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

function activate(context) {
  const command = vscode.workspace.getConfiguration("mundivar").get("serverPath", "mundivar");
  client = new LanguageClient(
    "mundivar",
    "Mundivar",
    { command, args: ["lsp"] },
    { documentSelector: [{ language: "mundivar" }] }
  );
  client.start();
  context.subscriptions.push({ dispose: () => client && client.stop() });
}

function deactivate() {
  return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
