import * as vscode from 'vscode';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import * as fs from 'node:fs';
import * as path from 'node:path';
import * as os from 'node:os';

const execFileAsync = promisify(execFile);
const diagnosticCollection = vscode.languages.createDiagnosticCollection('hryuk');
const output = vscode.window.createOutputChannel('HRYUK');
const languageKeywords = [
  'КРИК', 'ЧЕЛ', 'ЕСЛИ', 'ТОГДА', 'ИНАЧЕ', 'КОНЕЦ', 'ПОКА', 'ФУНКЦИЯ', 'ВЕРНИ',
  'ПРЕРВИ', 'ПРОДОЛЖАЙ', 'АХУЕТЬ', 'ПЕРЕПОЛОХ', 'ПОПЫТКА', 'СПАСАЙСЯ',
  'НАЧАЛЬНИК', 'ДЛЯ', 'ОТ', 'ДО', 'КАЖДОГО', 'В', 'ИМПОРТ', 'И', 'ИЛИ', 'НЕ',
  'ИСТИНА', 'ЛОЖЬ', 'ПУСТО'
];
const builtins = new Map([
  ['Длина', 'Длина(value) — количество элементов или символов.'],
  ['Строка', 'Строка(value) — преобразует значение в строку.'],
  ['Число', 'Число(value) — преобразует число или числовую строку в число.'],
  ['Абсолютное', 'Абсолютное(number) — абсолютное значение числа.'],
  ['Минимум', 'Минимум(a, b) — меньшее из двух чисел.'],
  ['Максимум', 'Максимум(a, b) — большее из двух чисел.'],
  ['Округлить', 'Округлить(number) — округляет до ближайшего целого; половины от нуля.'],
  ['Пол', 'Пол(number) — округляет вниз до целого.'],
  ['Потолок', 'Потолок(number) — округляет вверх до целого.'],
  ['Тип', 'Тип(value) — возвращает имя типа: число, строка, логическое значение, пустота, массив или функция.'],
  ['Случайное', 'Случайное(min, max) — случайное число в диапазоне.'],
  ['Время', 'Время() — текущее время Unix в секундах.'],
  ['Ввод', 'Ввод([prompt]) — читает строку из консоли.'],
  ['Добавить', 'Добавить(array, value) — добавляет элемент в массив.'],
  ['УдалитьПоследний', 'УдалитьПоследний(array) — удаляет последний элемент.'],
  ['Содержит', 'Содержит(text, part) — проверяет вхождение подстроки.'],
  ['НачинаетсяС', 'НачинаетсяС(text, prefix) — проверяет начало строки.'],
  ['ЗаканчиваетсяНа', 'ЗаканчиваетсяНа(text, suffix) — проверяет конец строки.'],
  ['Разделить', 'Разделить(text, separator) — делит строку на массив.'],
  ['Объединить', 'Объединить(parts, separator) — соединяет строки массива.'],
  ['Заменить', 'Заменить(text, from, to) — заменяет часть строки.'],
  ['Найти', 'Найти(text, part) — индекс подстроки или -1.'],
  ['ВерхнийРегистр', 'ВерхнийРегистр(text) — переводит строку в верхний регистр.'],
  ['НижнийРегистр', 'НижнийРегистр(text) — переводит строку в нижний регистр.'],
  ['Обрезать', 'Обрезать(text) — убирает пробелы по краям строки.'],
  ['ФайлЧитать', 'ФайлЧитать(path) — читает текстовый файл.'],
  ['ФайлЗаписать', 'ФайлЗаписать(path, text) — записывает текст в файл.'],
  ['ФайлДобавить', 'ФайлДобавить(path, text) — добавляет текст в файл.'],
  ['ФайлСуществует', 'ФайлСуществует(path) — проверяет наличие файла.'],
  ['ФайлУдалить', 'ФайлУдалить(path) — удаляет файл.']
]);

let runTerminal: vscode.Terminal | undefined;
let runTerminalExit: vscode.Disposable | undefined;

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

function extractLocation(text: string): { line: number; column: number } | undefined {
  const match = text.match(/\bat\s+(\d+):(\d+)\b/);
  if (!match) return undefined;
  return { line: Math.max(0, Number(match[1]) - 1), column: Math.max(0, Number(match[2]) - 1) };
}

async function checkFile(document = sourceDocument()): Promise<void> {
  if (!document) return;
  if (!await requireWorkspaceTrust()) return;
  const command = await ensureCli();
  if (!command) return;
  diagnosticCollection.delete(document.uri);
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
    const location = extractLocation(text);
    if (location) {
      const range = new vscode.Range(location.line, location.column, location.line, location.column + 1);
      diagnosticCollection.set(document.uri, [new vscode.Diagnostic(range, text.split(/\r?\n/)[0], vscode.DiagnosticSeverity.Error)]);
    }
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
    await sendCli(['run', document.fileName], path.dirname(document.fileName));
  });
  command('hryuk.checkFile', async () => checkFile());
  command('hryuk.compileFile', async () => {
    const document = sourceDocument(); if (!document) return;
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
    provideCompletionItems(document, position) {
      const prefix = document.lineAt(position.line).text.slice(0, position.character);
      const word = prefix.match(/[\p{L}_][\p{L}\p{N}_]*$/u)?.[0] ?? '';
      return [...languageKeywords, ...builtins.keys()].filter(value => value.toLocaleLowerCase().startsWith(word.toLocaleLowerCase())).map(value => {
        const item = new vscode.CompletionItem(value, builtins.has(value) ? vscode.CompletionItemKind.Function : vscode.CompletionItemKind.Keyword);
        item.detail = builtins.get(value) ?? 'Ключевое слово HRYUK';
        return item;
      });
    }
  }));
  context.subscriptions.push(vscode.languages.registerHoverProvider('hryuk', {
    provideHover(document, position) {
      const range = document.getWordRangeAtPosition(position, /[\p{L}_][\p{L}\p{N}_]*/u);
      const word = range && document.getText(range);
      const description = word && builtins.get(word);
      return description ? new vscode.Hover(new vscode.MarkdownString(`\`${word}\`\n\n${description}`), range) : undefined;
    }
  }));
  context.subscriptions.push(vscode.workspace.onDidSaveTextDocument(document => {
    if (isSource(document) && vscode.workspace.getConfiguration('hryuk').get('checkOnSave', false)) void checkFile(document);
  }));
  context.subscriptions.push(diagnosticCollection, output);
}

export function deactivate(): void {
  runTerminal?.dispose();
  runTerminalExit?.dispose();
  diagnosticCollection.dispose();
  output.dispose();
}
