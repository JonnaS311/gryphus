// Enlaces de la terminal: los hipervínculos OSC 8 que imprimen los agentes (p. ej.
// la URL de un PR en Claude Code).
//
// Sin `linkHandler`, xterm.js pregunta con `confirm()` ("Do you want to navigate to…
// WARNING: This link could potentially be dangerous") y luego usa `window.open`, que
// en la webview de Tauri no abre el navegador. Aquí el clic abre el enlace sin
// preguntar: se pasa a Rust, que lo abre en el navegador del sistema (comando
// `open_url`, que vuelve a comprobar que sea http/https).

/** `ILinkHandler` de xterm.js que manda cada enlace web a `open(uri)`. */
export function linkHandler(open) {
  return {
    activate(event, uri) {
      event?.preventDefault?.();
      if (isWebUrl(uri)) open(uri);
    },
    // xterm ya ignora los que no son http(s) (`file:`, `javascript:`…).
    allowNonHttpProtocols: false,
  };
}

/** `true` si `uri` es una URL http o https con servidor. */
export function isWebUrl(uri) {
  if (typeof uri !== 'string') return false;
  try {
    const url = new URL(uri);
    return (url.protocol === 'http:' || url.protocol === 'https:') && url.hostname !== '';
  } catch {
    return false;
  }
}
