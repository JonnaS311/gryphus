//! Símbolo de Gryphus, "ala de ramas": tres ramas de git (worktrees) que salen de un
//! mismo origen (el repositorio). Es copia de `docs/brand/gryphus-mark.svg` y
//! `gryphus-mark-small.svg`; si cambias el trazo, cámbialo allí y regenera los íconos
//! con `swift docs/brand/render-icons.swift`.

use leptos::prelude::*;

/// El color es `currentColor` y el tamaño lo da el CSS (`.logo`). `small` es la
/// versión para 20 px o menos: trazos más gruesos y nodos sólidos.
#[component]
pub fn Logo(#[prop(optional)] small: bool) -> impl IntoView {
    if small {
        view! {
            <svg class="logo" viewBox="0 0 64 64" aria-hidden="true">
                <g fill="none" stroke="currentColor" stroke-width="6.5" stroke-linecap="round">
                    <path d="M14 50C14 32 28 16 50 13"></path>
                    <path d="M14 50C20 38 32 29 50 28"></path>
                    <path d="M14 50C24 45 34 43 45 43"></path>
                </g>
                <g fill="currentColor">
                    <circle cx="50" cy="13" r="6"></circle>
                    <circle cx="50" cy="28" r="6"></circle>
                    <circle cx="45" cy="43" r="6"></circle>
                    <circle cx="14" cy="50" r="7"></circle>
                </g>
            </svg>
        }
        .into_any()
    } else {
        view! {
            <svg class="logo" viewBox="0 0 64 64" aria-hidden="true">
                <g fill="none" stroke="currentColor" stroke-linecap="round">
                    <path stroke-width="4.5" d="M14 50C14 33.52 25.73 18.72 44.6 14.03"></path>
                    <path stroke-width="4.5" d="M14 50C19.37 39.26 29.55 30.92 44.53 28.57"></path>
                    <path stroke-width="4.5" d="M14 50C22.31 45.85 30.62 43.76 39.5 43.18"></path>
                    <circle stroke-width="3.5" cx="50" cy="13" r="4.5"></circle>
                    <circle stroke-width="3.5" cx="50" cy="28" r="4.5"></circle>
                    <circle stroke-width="3.5" cx="45" cy="43" r="4.5"></circle>
                </g>
                <circle fill="currentColor" cx="14" cy="50" r="6"></circle>
            </svg>
        }
        .into_any()
    }
}
