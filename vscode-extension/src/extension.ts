import * as vscode from 'vscode';
import { execFile } from 'node:child_process';
import { spawn, ChildProcessWithoutNullStreams } from 'node:child_process';
import { promisify } from 'node:util';
import * as fs from 'node:fs';
import * as path from 'node:path';
import * as os from 'node:os';

const execFileAsync = promisify(execFile);
const diagnosticCollection = vscode.languages.createDiagnosticCollection('hryuk');
const output = vscode.window.createOutputChannel('HRYUK');
let runTerminal: vscode.Terminal | undefined;
let runTerminalExit: vscode.Disposable | undefined;
type LspProcess = ChildProcessWithoutNullStreams;
let languageServer: LspProcess | undefined;
let lspBuffer = Buffer.alloc(0);
let lspId = 0;
const lspPending = new Map<number, { resolve(value: unknown): void; reject(error: Error): void }>();

function lspSend(message: unknown): void {
  if (!languageServer?.stdin.writable) return;
  const body = Buffer.from(JSON.stringify(message), 'utf8');
  languageServer.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
  languageServer.stdin.write(body);
}

function lspRequest(method: string, params: unknown): Promise<any> {
  const id = ++lspId;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { lspPending.delete(id); reject(new Error(`LSP request timed out: ${method}`)); }, 8000);
    lspPending.set(id, { resolve: value => { clearTimeout(timer); resolve(value); }, reject });
    lspSend({ jsonrpc: '2.0', id, method, params });
  });
}

async function ensureLanguageServer(): Promise<boolean> {
  if (languageServer && languageServer.exitCode === null) return true;
  const command = await ensureCli();
  if (!command || !await requireWorkspaceTrust()) return false;
  languageServer = spawn(command, ['lsp'], { stdio: 'pipe' });
  const child = languageServer;
  lspBuffer = Buffer.alloc(0);
  child.stderr.on('data', (data: Buffer) => output.append(data.toString()));
  child.on('error', error => output.appendLine(`Ошибка запуска HRYUK Language Server: ${error.message}`));
  child.stdout.on('data', (data: Buffer) => {
    lspBuffer = Buffer.concat([lspBuffer, data]);
    while (true) {
      const boundary = lspBuffer.indexOf('\r\n\r\n');
      if (boundary < 0) break;
      const header = lspBuffer.subarray(0, boundary).toString('ascii');
      const length = Number(header.match(/content-length:\s*(\d+)/i)?.[1]);
      if (!Number.isFinite(length) || length < 0 || length > 16 * 1024 * 1024) { child.kill(); return; }
      if (lspBuffer.length < boundary + 4 + length) break;
      const body = lspBuffer.subarray(boundary + 4, boundary + 4 + length).toString('utf8');
      lspBuffer = lspBuffer.subarray(boundary + 4 + length);
      try {
        const message = JSON.parse(body) as { id?: number; result?: unknown; error?: { message: string }; method?: string; params?: any };
        if (typeof message.id === 'number') {
          const pending = lspPending.get(message.id);
          if (pending) { lspPending.delete(message.id); message.error ? pending.reject(new Error(message.error.message)) : pending.resolve(message.result); }
        } else if (message.method === 'textDocument/publishDiagnostics') {
          const uri = vscode.Uri.parse(message.params.uri);
          const diagnostics = (message.params.diagnostics ?? []).map((item: any) => {
            const range = new vscode.Range(item.range.start.line, item.range.start.character, item.range.end.line, item.range.end.character);
            return new vscode.Diagnostic(range, item.message, item.severity === 2 ? vscode.DiagnosticSeverity.Warning : vscode.DiagnosticSeverity.Error);
          });
          diagnosticCollection.set(uri, diagnostics);
        }
      } catch (error) { output.appendLine(`Некорректный ответ Language Server: ${String(error)}`); }
    }
  });
  child.on('exit', () => {
    if (languageServer === child) languageServer = undefined;
    for (const pending of lspPending.values()) pending.reject(new Error('HRYUK language service stopped'));
    lspPending.clear();
  });
  try {
    await lspRequest('initialize', { processId: process.pid, rootUri: vscode.workspace.workspaceFolders?.[0]?.uri.toString() ?? null, capabilities: {} });
    lspSend({ jsonrpc: '2.0', method: 'initialized', params: {} });
    for (const document of vscode.workspace.textDocuments) if (isSource(document)) syncDocument(document, true);
    return true;
  } catch (error) {
    output.appendLine(`Не удалось запустить диагностику HRYUK: ${String(error)}`);
    child.kill();
    return false;
  }
}

function syncDocument(document: vscode.TextDocument, opened = false): void {
  if (!languageServer || !isSource(document)) return;
  const textDocument = { uri: document.uri.toString(), languageId: 'hryuk', version: document.version };
  if (opened) lspSend({ jsonrpc: '2.0', method: 'textDocument/didOpen', params: { textDocument: { ...textDocument, text: document.getText() } } });
  else lspSend({ jsonrpc: '2.0', method: 'textDocument/didChange', params: { textDocument, contentChanges: [{ text: document.getText() }] } });
}

function isSource(document: vscode.TextDocument): boolean {
  return document.languageId === 'hryuk' && ['hry', 'hryk'].includes(path.extname(document.fileName).slice(1));
}

function quoteArg(value: string): string {
  const root = path.parse(value).root;
  if (path.isAbsolute(value)) {
    const trimmed = value.replace(/[\\/]+$/, '');
    value = trimmed.length < root.length ? root : trimmed;
  }
  if (process.platform === 'win32') return `'${value.replaceAll("'", "''")}'`;
  return `'${value.replaceAll("'", "'\\''")}'`;
}

function executable(configKey: 'executablePath' | 'compilerPath' = 'executablePath'): string | undefined {
  const configured = vscode.workspace.getConfiguration('hryuk').get<string>(configKey, '').trim();
  if (configured) return configured;
  const binary = process.platform === 'win32' ? 'hryuk.exe' : 'hryuk';
  const starts = [
    ...(vscode.workspace.workspaceFolders ?? []).map(folder => folder.uri.fsPath),
    ...(vscode.window.activeTextEditor ? [path.dirname(vscode.window.activeTextEditor.document.uri.fsPath)] : [])
  ];
  const visited = new Set<string>();
  for (const start of starts) {
    let directory = path.resolve(start);
    while (!visited.has(directory)) {
      visited.add(directory);
      if (fs.existsSync(path.join(directory, 'Cargo.toml'))) {
        for (const profile of ['release', 'debug']) {
          const candidate = path.join(directory, 'target', profile, binary);
          if (fs.existsSync(candidate)) return candidate;
        }
      }
      const parent = path.dirname(directory);
      if (parent === directory) break;
      directory = parent;
    }
  }
  const cargoHomes = [process.env.CARGO_HOME, path.join(os.homedir(), '.cargo')].filter((value): value is string => Boolean(value));
  for (const cargoHome of cargoHomes) {
    const candidate = path.join(cargoHome, 'bin', binary);
    if (fs.existsSync(candidate)) return candidate;
  }
  return binary;
}

async function showMissingCli(): Promise<void> {
  const action = await vscode.window.showErrorMessage(
    'HRYUK CLI не найден. Выполните `cargo install --path .` в корне репозитория или укажите путь к собранному hryuk.exe.',
    'Выбрать файл',
    'Инструкция'
  );
  if (action === 'Выбрать файл') await vscode.commands.executeCommand('hryuk.selectExecutable');
  else if (action === 'Инструкция') {
    output.appendLine('В корне репозитория: cargo build --release');
    output.appendLine('Затем укажите <репозиторий>/target/release/hryuk.exe в hryuk.executablePath.');
    output.appendLine('Либо выполните cargo install --path .; расширение также проверяет $CARGO_HOME/bin.');
    output.show(true);
  }
}

async function ensureCli(key: 'executablePath' | 'compilerPath' = 'executablePath'): Promise<string | undefined> {
  const command = executable(key);
  if (!command) return undefined;
  if (path.isAbsolute(command) && !fs.existsSync(command)) {
    const action = await vscode.window.showErrorMessage(`Не найден HRYUK CLI: ${command}`, 'Настроить путь', 'Как установить');
    if (action === 'Настроить путь') await vscode.commands.executeCommand('hryuk.selectExecutable');
    else if (action === 'Как установить') {
      output.appendLine('Из корня репозитория выполните: cargo build --release');
      output.show(true);
      vscode.window.showInformationMessage('Соберите CLI командой `cargo build --release` или задайте hryuk.executablePath.');
    }
    return undefined;
  }
  if (!path.isAbsolute(command)) {
    try { await execFileAsync(command, ['version']); }
    catch (error) {
      const e = error as NodeJS.ErrnoException;
      if (e.code === 'ENOENT') {
        await showMissingCli();
        return undefined;
      }
    }
  }
  return command;
}

function terminal(): vscode.Terminal {
  if (!runTerminal || runTerminal.exitStatus !== undefined) {
    runTerminalExit?.dispose();
    runTerminal = vscode.window.createTerminal({ name: 'HRYUK', cwd: vscode.workspace.workspaceFolders?.[0]?.uri });
    runTerminalExit = vscode.window.onDidCloseTerminal(closed => {
      if (closed === runTerminal) runTerminal = undefined;
    });
  }
  runTerminal.show(true);
  return runTerminal;
}

async function sendCli(args: string[], cwd: string, key: 'executablePath' | 'compilerPath' = 'executablePath'): Promise<void> {
  if (!await requireWorkspaceTrust()) return;
  const command = await ensureCli(key);
  if (!command) return;
  const full = [quoteArg(command), ...args.map(quoteArg)].join(' ');
  const changeDir = process.platform === 'win32' ? `Set-Location -LiteralPath ${quoteArg(cwd)}; ` : `cd ${quoteArg(cwd)} && `;
  terminal().sendText(changeDir + (process.platform === 'win32' ? '& ' : '') + full, true);
}

function sourceDocument(): vscode.TextDocument | undefined {
  const document = vscode.window.activeTextEditor?.document;
  if (!document || !isSource(document)) {
    void vscode.window.showWarningMessage('Откройте файл .hryk или .hry.');
    return undefined;
  }
  if (document.isUntitled) {
    void vscode.window.showWarningMessage('Сначала сохраните файл HRYUK на диск.');
    return undefined;
  }
  return document;
}

function findProjectRoot(start: string): string | undefined {
  let current = path.resolve(start);
  while (true) {
    if (fs.existsSync(path.join(current, 'hryuk.toml'))) return current;
    const parent = path.dirname(current);
    if (parent === current) return undefined;
    current = parent;
  }
}

function activeProjectRoot(): string | undefined {
  const file = vscode.window.activeTextEditor?.document.uri.fsPath;
  if (file) {
    const found = findProjectRoot(path.dirname(file));
    if (found) return found;
  }
  for (const folder of vscode.workspace.workspaceFolders ?? []) {
    const found = findProjectRoot(folder.uri.fsPath);
    if (found) return found;
  }
  return undefined;
}

async function checkFile(document = sourceDocument()): Promise<void> {
  if (!document) return;
  if (!await requireWorkspaceTrust()) return;
  const command = await ensureCli();
  if (!command) return;
  await document.save();
  output.appendLine(`> ${command} check ${document.fileName}`);
  try {
    const result = await execFileAsync(command, ['check', document.fileName], { cwd: path.dirname(document.fileName), encoding: 'utf8' });
    output.append(result.stdout);
    output.append(result.stderr);
    vscode.window.setStatusBarMessage('HRYUK: проверка пройдена', 2500);
  } catch (error) {
    const e = error as Error & { stdout?: string; stderr?: string };
    const text = `${e.stdout ?? ''}${e.stderr ?? ''}${e.message}`;
    output.appendLine(text);
    vscode.window.showErrorMessage('HRYUK: проверка завершилась с ошибками. Подробности — в панели Output → HRYUK.');
  }
}

async function requireWorkspaceTrust(): Promise<boolean> {
  if (vscode.workspace.isTrusted) return true;
  const action = await vscode.window.showWarningMessage(
    'Команды HRYUK доступны после включения Workspace Trust. Доверяйте папке только если доверяете её содержимому.',
    'Управление Workspace Trust'
  );
  if (action) await vscode.commands.executeCommand('workbench.trust.manage');
  return false;
}

async function createProject(): Promise<void> {
  const target = await vscode.window.showInputBox({
    title: 'Каталог нового проекта HRYUK',
    prompt: 'Введите полный путь к новому каталогу проекта',
    placeHolder: path.join(vscode.workspace.workspaceFolders?.[0]?.uri.fsPath ?? '', 'my-hryuk-project'),
    validateInput: value => value.trim() ? undefined : 'Укажите путь к каталогу проекта.'
  });
  if (!target) return;
  const command = await ensureCli();
  if (!command) return;
  const root = path.resolve(target.trim());
  try {
    const result = await execFileAsync(command, ['init', root], { cwd: path.dirname(root), encoding: 'utf8' });
    output.appendLine(result.stdout);
    output.append(result.stderr);
    const action = await vscode.window.showInformationMessage(`Создан проект HRYUK: ${root}`, 'Открыть проект');
    if (action) await vscode.commands.executeCommand('vscode.openFolder', vscode.Uri.file(root), { forceNewWindow: false });
  } catch (error) {
    const e = error as Error & { stderr?: string };
    output.appendLine(e.stderr ?? e.message);
    output.show(true);
    vscode.window.showErrorMessage(`Не удалось создать проект: ${e.stderr ?? e.message}`);
  }
}

export function activate(context: vscode.ExtensionContext): void {
  output.appendLine('HRYUK extension activated');
  const command = (id: string, handler: (...args: never[]) => unknown): void => {
    context.subscriptions.push(vscode.commands.registerCommand(id, handler));
  };
  command('hryuk.runFile', async () => {
    const document = sourceDocument(); if (!document) return;
    if (!await document.save()) return;
    await sendCli(['run', document.fileName], path.dirname(document.fileName));
  });
  command('hryuk.checkFile', async () => checkFile());
  command('hryuk.compileFile', async () => {
    const document = sourceDocument(); if (!document) return;
    if (!await document.save()) return;
    await sendCli(['compile', document.fileName], path.dirname(document.fileName), 'compilerPath');
  });
  command('hryuk.runBytecode', async () => {
    const editor = vscode.window.activeTextEditor;
    if (!editor || path.extname(editor.document.fileName).toLowerCase() !== '.hbc') {
      const selected = await vscode.window.showOpenDialog({ canSelectMany: false, filters: { 'HRYUK bytecode': ['hbc'] } });
      if (!selected?.[0]) return;
      await sendCli(['run', selected[0].fsPath], path.dirname(selected[0].fsPath));
    } else await sendCli(['run', editor.document.fileName], path.dirname(editor.document.fileName));
  });
  command('hryuk.stopExecution', () => {
    if (runTerminal) { runTerminal.dispose(); runTerminal = undefined; runTerminalExit?.dispose(); runTerminalExit = undefined; }
  });
  command('hryuk.createProject', async () => createProject());
  command('hryuk.buildProject', async () => {
    const root = activeProjectRoot();
    if (!root) { vscode.window.showErrorMessage('Не найден hryuk.toml в открытом проекте.'); return; }
    await sendCli(['build', root], root, 'compilerPath');
  });
  command('hryuk.runProject', async () => {
    const root = activeProjectRoot();
    if (!root) { vscode.window.showErrorMessage('Не найден hryuk.toml в открытом проекте.'); return; }
    await sendCli(['run', root], root);
  });
  command('hryuk.selectExecutable', async () => {
    const selected = await vscode.window.showOpenDialog({ canSelectMany: false, openLabel: 'Выбрать HRYUK CLI', filters: process.platform === 'win32' ? { Executable: ['exe'] } : undefined });
    if (selected?.[0]) await vscode.workspace.getConfiguration('hryuk').update('executablePath', selected[0].fsPath, vscode.ConfigurationTarget.Global);
  });

  context.subscriptions.push(vscode.languages.registerCompletionItemProvider('hryuk', {
    async provideCompletionItems(document, position) {
      if (!await ensureLanguageServer()) return [];
      syncDocument(document, false);
      try {
        const result = await lspRequest('textDocument/completion', { textDocument: { uri: document.uri.toString() }, position });
        return (result?.items ?? []).map((entry: any) => {
          const item = new vscode.CompletionItem(entry.label, entry.kind === 3 ? vscode.CompletionItemKind.Function : entry.kind === 14 ? vscode.CompletionItemKind.Keyword : vscode.CompletionItemKind.Variable);
          item.detail = entry.detail;
          item.insertText = entry.insertText ? new vscode.SnippetString(entry.insertText) : entry.label;
          return item;
        });
      } catch (error) { output.appendLine(`Автодополнение HRYUK: ${String(error)}`); return []; }
    }
  }, '.', '('));
  context.subscriptions.push(vscode.languages.registerHoverProvider('hryuk', {
    async provideHover(document, position) {
      if (!await ensureLanguageServer()) return undefined;
      syncDocument(document, false);
      try {
        const result = await lspRequest('textDocument/hover', { textDocument: { uri: document.uri.toString() }, position });
        const value = result?.contents?.value;
        return value ? new vscode.Hover(new vscode.MarkdownString(value)) : undefined;
      } catch (error) { output.appendLine(`Подсказка HRYUK: ${String(error)}`); return undefined; }
    }
  }));
  context.subscriptions.push(vscode.workspace.onDidOpenTextDocument(document => {
    if (isSource(document)) void ensureLanguageServer().then(started => { if (started) syncDocument(document, true); });
  }));
  context.subscriptions.push(vscode.workspace.onDidChangeTextDocument(event => syncDocument(event.document)));
  context.subscriptions.push(vscode.workspace.onDidCloseTextDocument(document => {
    if (languageServer && isSource(document)) lspSend({ jsonrpc: '2.0', method: 'textDocument/didClose', params: { textDocument: { uri: document.uri.toString() } } });
  }));
  context.subscriptions.push(vscode.workspace.onDidSaveTextDocument(document => {
    if (languageServer && isSource(document)) lspSend({ jsonrpc: '2.0', method: 'textDocument/didSave', params: { textDocument: { uri: document.uri.toString() }, text: document.getText() } });
    if (isSource(document) && vscode.workspace.getConfiguration('hryuk').get('checkOnSave', false)) void checkFile(document);
  }));
  for (const document of vscode.workspace.textDocuments) if (isSource(document)) void ensureLanguageServer().then(started => { if (started) syncDocument(document, true); });
  context.subscriptions.push(diagnosticCollection, output);
}

export function deactivate(): void {
  languageServer?.kill();
  runTerminal?.dispose();
  runTerminalExit?.dispose();
  diagnosticCollection.dispose();
  output.dispose();
}
