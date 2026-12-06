// Enlaces de la terminal: se abren sin el `confirm()` de xterm.js y solo si son web.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { linkHandler, isWebUrl } from '../src/links.js';

test('un clic en un enlace web lo abre directamente', () => {
  const opened = [];
  const handler = linkHandler((uri) => opened.push(uri));
  let prevented = false;
  const event = { preventDefault: () => (prevented = true) };

  handler.activate(event, 'https://github.com/org/repo/pull/123');
  handler.activate(undefined, 'http://localhost:3000/a?b=1&c=2#x');

  assert.deepEqual(opened, [
    'https://github.com/org/repo/pull/123',
    'http://localhost:3000/a?b=1&c=2#x',
  ]);
  assert.equal(prevented, true, 'el clic no llega a la webview');
});

test('xterm no entrega enlaces que no son http(s)', () => {
  assert.equal(linkHandler(() => {}).allowNonHttpProtocols, false);
});

test('los enlaces que no son web no se abren', () => {
  const opened = [];
  const handler = linkHandler((uri) => opened.push(uri));
  for (const uri of [
    'javascript:alert(1)',
    'file:///etc/passwd',
    'mailto:a@b.c',
    'vscode://file/x',
    'https://',
    'no es una url',
    '',
    undefined,
  ]) {
    handler.activate({ preventDefault() {} }, uri);
  }
  assert.deepEqual(opened, []);
});

test('isWebUrl distingue http y https de lo demás', () => {
  assert.equal(isWebUrl('https://example.com'), true);
  assert.equal(isWebUrl('HTTPS://EXAMPLE.COM/x'), true);
  assert.equal(isWebUrl('http://127.0.0.1:8080'), true);
  assert.equal(isWebUrl('ftp://example.com'), false);
  assert.equal(isWebUrl('data:text/html,hola'), false);
  assert.equal(isWebUrl(42), false);
});
