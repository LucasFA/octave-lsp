// Runs inside VS Code, with the extension installed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const vscode = require("vscode");

/** Waits until a function returns something, since the server answers when it's ready. */
async function until(description, get) {
    for (let attempt = 0; attempt < 100; attempt++) {
        const value = await get();
        if (value) {
            return value;
        }
        await new Promise((resolve) => setTimeout(resolve, 200));
    }
    throw new Error(`timed out waiting for ${description}`);
}

exports.run = async () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), "octave-lsp-test-"));
    try {
        const file = path.join(directory, "f.m");
        fs.writeFileSync(file, "function f (x)\n  % Does something.\n  y = );\nend\n");
        const document = await vscode.workspace.openTextDocument(file);
        assert.equal(document.languageId, "octave");
        await vscode.window.showTextDocument(document);

        const extension = vscode.extensions.getExtension("LucasFA.octave-lsp");
        assert.ok(extension, "the extension isn't installed");
        await extension.activate();

        const [diagnostic] = await until("diagnostics", () => {
            const diagnostics = vscode.languages.getDiagnostics(document.uri);
            return diagnostics.length > 0 && diagnostics;
        });
        assert.equal(diagnostic.message, "expected expression, but found ')'");
        assert.equal(diagnostic.range.start.line, 2);

        const [hover] = await vscode.commands.executeCommand(
            "vscode.executeHoverProvider", document.uri, new vscode.Position(0, 9)
        );
        assert.match(hover.contents[0].value, /Does something\./);

        const edit = new vscode.WorkspaceEdit();
        edit.insert(document.uri, new vscode.Position(4, 0), "f (");
        await vscode.workspace.applyEdit(edit);
        const help = await vscode.commands.executeCommand(
            "vscode.executeSignatureHelpProvider", document.uri, new vscode.Position(4, 3), "("
        );
        assert.equal(help.signatures[0].label, "f (x)");
    } finally {
        fs.rmSync(directory, { recursive: true, force: true });
    }
};
