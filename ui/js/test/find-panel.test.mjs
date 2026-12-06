// Contador del panel de búsqueda del editor: mismo formato que el del diff.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EditorState, EditorSelection } from '@codemirror/state';
import { SearchQuery } from '@codemirror/search';
import { countMatches, countLabel } from '../src/find-panel.js';

const state = (doc, anchor = 0, head = anchor) =>
  EditorState.create({ doc, selection: EditorSelection.single(anchor, head) });

test('cuenta los aciertos y ubica el actual por la selección', () => {
  const q = new SearchQuery({ search: 'foo' });
  assert.deepEqual(countMatches(state('foo Foo FOO', 0), q), { total: 3, current: null });
  assert.deepEqual(countMatches(state('foo Foo FOO', 4, 7), q), { total: 3, current: 1 });
  const cs = new SearchQuery({ search: 'foo', caseSensitive: true });
  assert.deepEqual(countMatches(state('foo Foo FOO', 0), cs), { total: 1, current: null });
});

test('una búsqueda vacía no cuenta nada', () => {
  assert.deepEqual(countMatches(state('abc'), new SearchQuery({ search: '' })), { total: 0, current: null });
});

test('el contador se lee como en el diff', () => {
  assert.equal(countLabel('', { total: 0, current: null }), '');
  assert.equal(countLabel('x', { total: 0, current: null }), 'Sin resultados');
  assert.equal(countLabel('x', { total: 5, current: null }), '5');
  assert.equal(countLabel('x', { total: 5, current: 1 }), '2 de 5');
  assert.equal(countLabel('x', { total: 10000, current: null }), '9999+');
});
