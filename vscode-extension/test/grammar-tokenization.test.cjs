const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const textmate = require('vscode-textmate');
const oniguruma = require('vscode-oniguruma');

const root = path.resolve(__dirname, '..');
const grammarPath = path.join(root, 'syntaxes', 'hryuk.tmLanguage.json');

test('TextMate emits distinct scopes for HRYUK editor syntax', async () => {
  const wasmFile = fs.readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm'));
  await oniguruma.loadWASM(wasmFile.buffer.slice(wasmFile.byteOffset, wasmFile.byteOffset + wasmFile.byteLength));
  const grammarJson = JSON.parse(fs.readFileSync(grammarPath, 'utf8'));
  const registry = new textmate.Registry({
    onigLib: Promise.resolve({
      createOnigScanner: patterns => new oniguruma.OnigScanner(patterns),
      createOnigString: value => new oniguruma.OnigString(value)
    }),
    loadGrammar: async scopeName => scopeName === grammarJson.scopeName ? grammarJson : null
  });
  const grammar = await registry.loadGrammar(grammarJson.scopeName);
  const lines = [
    'ЧЕЛ счётчик = 1',
    'ПОКА счётчик <= 5',
    '    КРИК Длина("мир") + счётчик',
    'ФУНКЦИЯ сумма(а, б)',
    '    ВЕРНИ а + б',
    'КОНЕЦ'
  ];
  const scopes = lines.flatMap(line => grammar.tokenizeLine(line).tokens.map(token => token.scopes.at(-1)));
  for (const scope of [
    'keyword.declaration.variable.hryuk',
    'variable.other.readwrite.hryuk',
    'constant.numeric.hryuk',
    'keyword.control.hryuk',
    'keyword.operator.comparison.hryuk',
    'support.function.hryuk',
    'keyword.operator.arithmetic.hryuk',
    'storage.type.function.hryuk',
    'variable.parameter.hryuk'
  ]) assert.ok(scopes.includes(scope), `missing token scope ${scope}; emitted: ${scopes.join(', ')}`);
});
