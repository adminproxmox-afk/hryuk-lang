const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const readJson = name => JSON.parse(fs.readFileSync(path.join(root, name), 'utf8'));
const assertRegexRules = rule => {
  for (const key of ['match', 'begin', 'end']) if (rule[key]) assert.doesNotThrow(() => new RegExp(rule[key], 'u'), `${key}: ${rule[key]}`);
  for (const nested of rule.patterns ?? []) assertRegexRules(nested);
};

test('contributes both the CLI source extension and requested alias', () => {
  const manifest = readJson('package.json');
  const language = manifest.contributes.languages.find(item => item.id === 'hryuk');
  assert.deepEqual(language.extensions, ['.hryk', '.hry']);
  assert.equal(language.configuration, './language-configuration.json');
});

test('snippets and grammar resources are valid and point to real HRYUK syntax', () => {
  const snippets = readJson('snippets/hryuk.json');
  const prefixes = Object.values(snippets).map(item => item.prefix);
  for (const prefix of ['main', 'function', 'if', 'ifelse', 'while', 'try', 'print', 'array']) assert.ok(prefixes.includes(prefix));
  const grammar = readJson('syntaxes/hryuk.tmLanguage.json');
  assert.equal(grammar.scopeName, 'source.hryuk');
  assert.match(grammar.repository.comments.begin, /#/);
  assert.match(grammar.repository.identifiers.match, /\\p\{L\}/);
  assert.ok(!grammar.repository.keywords.match.includes('ИНАЧЕЕСЛИ'));
  for (const rule of Object.values(grammar.repository)) assertRegexRules(rule);
  assert.match(grammar.repository.keywords.name, /^keyword\.control/);
  assert.match(grammar.repository['function-calls'].name, /^entity\.name\.function/);
  assert.match(grammar.repository['logical-operators'].name, /^keyword\.operator\.logical/);
  assert.match(grammar.repository['assignment-operator'].name, /^keyword\.operator\.assignment/);
});

test('all contributed command IDs are registered by extension activation source', () => {
  const manifest = readJson('package.json');
  const source = fs.readFileSync(path.join(root, 'src', 'extension.ts'), 'utf8');
  for (const command of manifest.contributes.commands) assert.ok(source.includes(`'${command.command}'`), command.command);
});

test('untrusted command warning offers the VS Code trust manager', () => {
  const source = fs.readFileSync(path.join(root, 'src', 'extension.ts'), 'utf8');
  assert.match(source, /Управление Workspace Trust/);
  assert.match(source, /workbench\.trust\.manage/);
});

test('CLI discovery checks Cargo build outputs and the Cargo install bin directory', () => {
  const source = fs.readFileSync(path.join(root, 'src', 'extension.ts'), 'utf8');
  assert.match(source, /'release', 'debug'/);
  assert.match(source, /process\.env\.CARGO_HOME/);
  assert.match(source, /\.cargo/);
  assert.match(source, /cargo install --path \./);
});
