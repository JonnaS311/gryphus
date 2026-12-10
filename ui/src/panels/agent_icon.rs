//! Icono del proveedor de un agente, coloreado según su estado (verde activo, gris
//! inactivo; amarillo al arrancar y rojo si falló). Ocupa el lugar del antiguo punto
//! de estado: el SVG se pinta con `currentColor` y la clase de estado pone el color.
//!
//! Claude y OpenCode usan los trazos de Material Icon Theme (MIT, `ui/icons/`); Codex,
//! el `>_` con el que se presenta su CLI; Antigravity, un arco.

use leptos::prelude::*;

use crate::logic;
use crate::settings;
use gryphus_ipc::AgentStatusDto;

const CLAUDE: &[&str] = &[
    "m14.375 6.48.49.28v.209l-.14.489-5.937 1.397-.558-1.387z",
    "m12.155 2.373.683.143.182.224.173.535-.072.342-3.983 5.447L7.81 7.737l3.673-4.82z",
    "m8.719 1.522.419-.28.349.14.349.49-.957 5.748-.65-.441-.279-.769.49-4.33z",
    "m4.239 1.614.43-.55L4.95 1l.558.081.275.216 2.004 4.442.724 2.11-.848.471-3.231-5.864z",
    "m2.154 4.665-.14-.56.42-.488.488.07h.14l2.933 2.165.908.698 1.257.978-.698 1.187-.629-.489-.419-.419-4.05-2.863z",
    "M1.316 8.296 1 7.946v-.31l.316-.108 3.562.21 3.491.279-.113.695-6.66-.346z",
    "M3.411 11.931h-.698l-.278-.32v-.382l1.186-.838 4.82-3.068.487.833z",
    "m4.738 13.883-.28.07-.418-.21.07-.35 4.12-5.446.558.768-3.072 4.05z",
    "m8.23 14.581-.21.28-.419.14-.349-.28-.21-.42L8.09 8.646l.629.07z",
    "M11.791 13.045v.558l-.07.21-.279.14-.489-.066-3.356-4.996 1.331-1.014 1.117 2.025.105.733z",
    "m13.398 12.207.07.349-.21.279-.21-.07-1.187-.838-1.815-1.606-1.397-.978.419-1.326.698.419.42.768z",
    "m12.49 8.645 1.746.14.419.28.279.418v.302l-.768.327-3.911-.978-1.606-.07.419-1.466 1.117.838z",
];
/// Marco con la ventana inferior rellena a media tinta (en el original, otro gris).
const OPENCODE_FRAME: &str = "M2 1h12v14H2zm3 3v8h6V4z";
const OPENCODE_FILL: &str = "M5 7h6v5H5z";
const CODEX: &str = "M2 4.4 3.4 3l4.5 4.5L3.4 12 2 10.6l3.1-3.1zM8.5 11H14v2H8.5z";
const ANTIGRAVITY: &str =
    "M8 2C4.9 2 2.9 6.2 1.5 14h3C5.5 8.3 6.6 5.8 8 5.8s2.5 2.5 3.5 8.2h3C13.1 6.2 11.1 2 8 2z";
/// Proveedor desconocido (versión más nueva del backend): un círculo, como el punto.
const UNKNOWN: &str = "M8 4a4 4 0 1 1 0 8 4 4 0 0 1 0-8z";

/// `provider` es el id del IPC (`claude`, `codex`…). `data-provider` y `data-status`
/// quedan en el DOM para las pruebas E2E.
#[component]
pub fn AgentIcon(provider: String, status: AgentStatusDto) -> impl IntoView {
    let (class, label) = logic::status_badge(&status);
    let title = format!("{} · {label}", settings::provider_label(&provider));
    let shapes = match provider.as_str() {
        "claude" => CLAUDE
            .iter()
            .map(|d| view! { <path d=*d/> })
            .collect_view()
            .into_any(),
        "opencode" => view! {
            <path d=OPENCODE_FRAME fill-rule="evenodd"/>
            <path d=OPENCODE_FILL opacity="0.45"/>
        }
        .into_any(),
        "codex" => view! { <path d=CODEX/> }.into_any(),
        "antigravity" => view! { <path d=ANTIGRAVITY/> }.into_any(),
        _ => view! { <path d=UNKNOWN/> }.into_any(),
    };
    view! {
        <span
            class=format!("agent-icon {class}")
            title=title.clone()
            role="img"
            aria-label=title
            data-provider=provider
            data-status=class
        >
            <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
                {shapes}
            </svg>
        </span>
    }
}
