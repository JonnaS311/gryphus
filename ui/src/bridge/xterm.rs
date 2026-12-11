//! Terminal xterm.js (ver ui/js/src/index.js → createTerminal).

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    type JsTerminal;

    #[wasm_bindgen(js_namespace = GryphusJs, js_name = createTerminal)]
    fn create_terminal(
        el: &JsValue,
        on_data: &JsValue,
        on_resize: &JsValue,
        on_paste_non_text: &JsValue,
        on_open_link: &JsValue,
        name: &str,
    ) -> JsTerminal;

    #[wasm_bindgen(method)]
    fn channel(this: &JsTerminal) -> JsValue;
    #[wasm_bindgen(method)]
    fn reset(this: &JsTerminal);
    #[wasm_bindgen(method)]
    fn fit(this: &JsTerminal);
    #[wasm_bindgen(method)]
    fn focus(this: &JsTerminal);
    #[wasm_bindgen(method)]
    fn write(this: &JsTerminal, text: &str);
    #[wasm_bindgen(method)]
    fn paste(this: &JsTerminal, text: &str);
    #[wasm_bindgen(method)]
    fn dispose(this: &JsTerminal);
}

/// Canal de Tauri cuya salida escribe directamente en la terminal (sin pasar por WASM).
pub struct TerminalChannel(JsValue);

impl TerminalChannel {
    pub(super) fn as_js(&self) -> &JsValue {
        &self.0
    }
}

/// Qué terminal es: la de los agentes o la de las consolas del sistema. Las e2e
/// leen el texto de cada una por este nombre (`GryphusJs.debugTerminalText`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    Agent,
    Shell,
}

impl TerminalKind {
    fn name(self) -> &'static str {
        match self {
            TerminalKind::Agent => "agent",
            TerminalKind::Shell => "shell",
        }
    }
}

pub struct Terminal {
    js: JsTerminal,
    _on_data: Closure<dyn FnMut(String)>,
    _on_resize: Closure<dyn FnMut(u16, u16)>,
    _on_paste: Closure<dyn FnMut()>,
    _on_open_link: Closure<dyn FnMut(String)>,
}

impl Terminal {
    /// Carga el pegamento JS si hace falta y crea la terminal. `on_open_link` recibe
    /// los enlaces web en los que se hace clic (ui/js/src/links.js).
    pub async fn create(
        kind: TerminalKind,
        el: &impl AsRef<JsValue>,
        on_data: impl FnMut(String) + 'static,
        on_resize: impl FnMut(u16, u16) + 'static,
        on_paste_non_text: impl FnMut() + 'static,
        on_open_link: impl FnMut(String) + 'static,
    ) -> Result<Self, String> {
        super::glue::ensure_loaded().await?;
        Ok(Self::new(
            kind,
            el,
            on_data,
            on_resize,
            on_paste_non_text,
            on_open_link,
        ))
    }

    fn new(
        kind: TerminalKind,
        el: &impl AsRef<JsValue>,
        on_data: impl FnMut(String) + 'static,
        on_resize: impl FnMut(u16, u16) + 'static,
        on_paste_non_text: impl FnMut() + 'static,
        on_open_link: impl FnMut(String) + 'static,
    ) -> Self {
        let on_data = Closure::<dyn FnMut(String)>::new(on_data);
        let on_resize = Closure::<dyn FnMut(u16, u16)>::new(on_resize);
        let on_paste = Closure::<dyn FnMut()>::new(on_paste_non_text);
        let on_open_link = Closure::<dyn FnMut(String)>::new(on_open_link);
        let js = create_terminal(
            el.as_ref(),
            on_data.as_ref(),
            on_resize.as_ref(),
            on_paste.as_ref(),
            on_open_link.as_ref(),
            kind.name(),
        );
        Self {
            js,
            _on_data: on_data,
            _on_resize: on_resize,
            _on_paste: on_paste,
            _on_open_link: on_open_link,
        }
    }

    pub fn channel(&self) -> TerminalChannel {
        TerminalChannel(self.js.channel())
    }

    pub fn reset(&self) {
        self.js.reset();
    }

    /// Ajusta al contenedor e informa el tamaño (dispara `on_resize`).
    pub fn fit(&self) {
        self.js.fit();
    }

    pub fn focus(&self) {
        self.js.focus();
    }

    pub fn write(&self, text: &str) {
        self.js.write(text);
    }

    /// Escribe `text` como si el usuario lo pegara (llega al agente).
    pub fn paste(&self, text: &str) {
        self.js.paste(text);
    }

    pub fn dispose(&self) {
        self.js.dispose();
    }
}
