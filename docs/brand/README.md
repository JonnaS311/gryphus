# Identidad visual

<img src="gryphus-icon.svg" width="128" alt="Ícono de Gryphus">

## El símbolo: ala de ramas

Tres ramas de git salen de un mismo origen y forman el ala del grifo: un repositorio
que se abre en varios worktrees, cada uno con su agente. El nodo sólido es el
repositorio y los anillos son los worktrees.

| Archivo | Uso |
|---|---|
| [`gryphus-mark.svg`](gryphus-mark.svg) | El símbolo, para más de 20 px. Fondo transparente: los anillos son huecos de verdad. |
| [`gryphus-mark-small.svg`](gryphus-mark-small.svg) | Versión para 20 px o menos: trazos más gruesos y nodos sólidos, que no se cierran al reducirse. |
| [`gryphus-icon.svg`](gryphus-icon.svg) | Ícono de la app en vectores. Lo genera el script de abajo; no se edita a mano. |

En la interfaz el símbolo es el componente `Logo` (`ui/src/panels/logo.rs`), con el
mismo trazo y `currentColor`: la barra superior usa la versión pequeña (18 px) y la
pantalla de bienvenida la normal (72 px).

## Colores

Son los de la interfaz (`ui/style.css`):

| | Color | Variable |
|---|---|---|
| Símbolo | `#6aa7ff` | `--accent` |
| Fondo del ícono | `#1b1e24` | `--panel` |
| Borde del ícono | `#2a2e37` | `--border` |
| Fondo de la app | `#15171c` | `--bg` |

Sobre fondo claro, el símbolo va en una sola tinta `#15171c`.

## Íconos de la aplicación

`src-tauri/icons/icon.png`, `icon.ico` e `icon.icns` se generan desde los SVG de esta
carpeta. En macOS, desde la raíz del repo:

```sh
swift docs/brand/render-icons.swift
```

El script solo necesita Xcode Command Line Tools. Dibuja cada tamaño desde el vector
(a 48 px o menos con la versión pequeña) y usa dos encuadres: en Windows y Linux el
cuadrado ocupa casi todo el lienzo; en macOS sigue la retícula del sistema (824 px de
cuadrado en un lienzo de 1024), para que el ícono tenga el mismo tamaño que los demás
en el Dock.
