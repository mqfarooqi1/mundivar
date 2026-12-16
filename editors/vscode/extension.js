// Starts `weltra lsp` for .wlt files. Highlighting works without it.
const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

function activate(context) {
  const command = vscode.workspace.getConfiguration("weltra").get("serverPath", "weltra");
  client = new LanguageClient(
    "weltra",
    "Weltra",
    { command, args: ["lsp"] },
    { documentSelector: [{ language: "weltra" }] }
  );
  client.start();
  context.subscriptions.push({ dispose: () => client && client.stop() });
}

function deactivate() {
  return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
