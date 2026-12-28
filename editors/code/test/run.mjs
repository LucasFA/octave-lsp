// Tests a packaged extension in VS Code: node test/run.mjs <file.vsix>
import { runTests, runVSCodeCommand } from "@vscode/test-electron";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import * as path from "node:path";

const vsix = path.resolve(process.argv[2]);
const directory = import.meta.dirname;
const profile = mkdtempSync(path.join(tmpdir(), "octave-lsp-"));
const profileArgs = [
    `--extensions-dir=${path.join(profile, "extensions")}`,
    `--user-data-dir=${path.join(profile, "data")}`,
];
// VS Code doesn't run as root otherwise, which is usual in containers
if (process.getuid?.() === 0) {
    profileArgs.push("--no-sandbox");
}

try {
    await runVSCodeCommand(["--install-extension", vsix, ...profileArgs]);
    await runTests({
        // This one only exists to run the tests, so that ours is used as it was installed
        extensionDevelopmentPath: path.join(directory, "runner"),
        extensionTestsPath: path.join(directory, "extension.test.js"),
        launchArgs: [...profileArgs, "--disable-workspace-trust"],
    });
} finally {
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
