// Panel de búsqueda (Ctrl+F) del editor con el mismo aspecto que el del diff
// (ui/src/views/diff.rs → `.find-bar`): flotante arriba a la derecha, con contador,
// "Aa", anterior/siguiente y cerrar. Además, una fila opcional para reemplazar.

import { EditorView, runScopeHandlers } from '@codemirror/view';
import {
  SearchQuery,
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  replaceAll,
  replaceNext,
  setSearchQuery,
} from '@codemirror/search';

/** Más aciertos que esto no se cuentan (el contador muestra "N+"). */
const MAX_COUNT = 9999;

function el(tag, attrs = {}, children = []) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k.startsWith('on')) node.addEventListener(k.slice(2), v);
    else node.setAttribute(k, v);
  }
  node.append(...children);
  return node;
}

/**
 * Posición del acierto actual (el que coincide con la selección) y total.
 * `current` es `null` si la selección no está sobre un acierto.
 */
export function countMatches(state, query) {
  if (!query.valid) return { total: 0, current: null };
  const sel = state.selection.main;
  const cursor = query.getCursor(state);
  let total = 0;
  let current = null;
  for (let m = cursor.next(); !m.done; m = cursor.next()) {
    if (m.value.from === sel.from && m.value.to === sel.to) current = total;
    total++;
    if (total > MAX_COUNT) break;
  }
  return { total, current };
}

/** Texto del contador, como en el diff. */
export function countLabel(search, { total, current }) {
  if (!search) return '';
  if (total === 0) return 'Sin resultados';
  const n = total > MAX_COUNT ? `${MAX_COUNT}+` : String(total);
  return current === null ? n : `${current + 1} de ${n}`;
}

/** `createPanel` para `search({ createPanel })`. */
export function createFindPanel(view) {
  let query = getSearchQuery(view.state);

  const commit = () => {
    const next = new SearchQuery({
      search: input.value,
      caseSensitive: caseBtn.getAttribute('aria-pressed') === 'true',
      replace: replaceInput.value,
    });
    if (!next.eq(query)) {
      query = next;
      view.dispatch({ effects: setSearchQuery.of(next) });
    }
  };

  const onKey = (ev) => {
    if (runScopeHandlers(view, ev, 'search-panel')) {
      ev.preventDefault();
      return;
    }
    if (ev.key === 'Enter') {
      ev.preventDefault();
      if (ev.target === replaceInput) replaceNext(view);
      else (ev.shiftKey ? findPrevious : findNext)(view);
    } else if (ev.key === 'Escape') {
      ev.preventDefault();
      closeSearchPanel(view);
      view.focus();
    }
  };

  const input = el('input', {
    class: 'find-input',
    placeholder: 'Buscar en el archivo',
    spellcheck: 'false',
    'aria-label': 'Buscar',
    'main-field': 'true',
    oninput: commit,
    onkeydown: onKey,
  });
  const count = el('span', { class: 'find-count muted' });
  const button = (label, title, run, extra = {}) =>
    el('button', { class: 'icon', type: 'button', title, onclick: run, ...extra }, [label]);

  const caseBtn = button('Aa', 'Distinguir mayúsculas y minúsculas', () => {
    const on = caseBtn.getAttribute('aria-pressed') !== 'true';
    caseBtn.setAttribute('aria-pressed', String(on));
    caseBtn.classList.toggle('on', on);
    commit();
  }, { 'aria-pressed': 'false' });
  const prevBtn = button('↑', 'Anterior (Mayús+Enter)', () => findPrevious(view));
  const nextBtn = button('↓', 'Siguiente (Enter)', () => findNext(view));
  const closeBtn = button('×', 'Cerrar (Esc)', () => {
    closeSearchPanel(view);
    view.focus();
  });

  const replaceInput = el('input', {
    class: 'find-input',
    placeholder: 'Reemplazar',
    spellcheck: 'false',
    'aria-label': 'Reemplazar',
    oninput: commit,
    onkeydown: onKey,
  });
  const replaceOne = button('Reemplazar', 'Reemplazar (Enter)', () => replaceNext(view), { class: 'find-text-btn' });
  const replaceEvery = button('Todos', 'Reemplazar todos', () => replaceAll(view), { class: 'find-text-btn' });
  const replaceRow = el('div', { class: 'find-row find-replace', hidden: '' }, [replaceInput, replaceOne, replaceEvery]);

  const toggle = button('›', 'Mostrar reemplazar', () => {
    const open = replaceRow.hasAttribute('hidden');
    replaceRow.toggleAttribute('hidden', !open);
    toggle.classList.toggle('open', open);
    toggle.title = open ? 'Ocultar reemplazar' : 'Mostrar reemplazar';
    (open ? replaceInput : input).focus();
  }, { class: 'icon find-toggle' });

  const dom = el('div', { class: 'find-bar cm-find', role: 'search', 'aria-label': 'Buscar en el archivo' }, [
    toggle,
    el('div', { class: 'find-rows' }, [
      el('div', { class: 'find-row' }, [input, count, caseBtn, prevBtn, nextBtn, closeBtn]),
      replaceRow,
    ]),
  ]);

  const refresh = (state) => {
    const stats = countMatches(state, query);
    count.textContent = countLabel(query.search, stats);
    prevBtn.disabled = nextBtn.disabled = stats.total === 0;
    replaceOne.disabled = replaceEvery.disabled = stats.total === 0 || state.readOnly;
  };

  const sync = (q) => {
    query = q;
    if (input.value !== q.search) input.value = q.search;
    if (replaceInput.value !== q.replace) replaceInput.value = q.replace;
    caseBtn.setAttribute('aria-pressed', String(q.caseSensitive));
    caseBtn.classList.toggle('on', q.caseSensitive);
  };
  sync(query);
  refresh(view.state);

  return {
    dom,
    top: true,
    mount() {
      input.select();
    },
    update(update) {
      for (const tr of update.transactions) {
        for (const effect of tr.effects) {
          if (effect.is(setSearchQuery) && !effect.value.eq(query)) sync(effect.value);
        }
      }
      if (update.docChanged || update.selectionSet || update.transactions.some((tr) => tr.effects.length)) {
        refresh(update.state);
      }
    },
  };
}

/** Aciertos con los mismos colores que el diff (`.find-hit` en ui/style.css). */
export const findTheme = EditorView.theme({
  '.cm-searchMatch': {
    backgroundColor: 'rgba(229, 192, 123, 0.35)',
    outline: '1px solid rgba(229, 192, 123, 0.5)',
    borderRadius: '2px',
  },
  '.cm-searchMatch.cm-searchMatch-selected': {
    backgroundColor: 'rgba(255, 166, 0, 0.75)',
    outline: '1px solid #ffa600',
  },
  '.cm-searchMatch.cm-searchMatch-selected *': { color: '#15171c' },
});
