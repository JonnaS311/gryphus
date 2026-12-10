// Genera los íconos de la app a partir del símbolo de docs/brand/.
//
// Uso (macOS, desde la raíz del repo; solo necesita Xcode Command Line Tools):
//
//     swift docs/brand/render-icons.swift
//
// Escribe:
// - src-tauri/icons/icon.png   256 px (Linux y el ícono de la ventana)
// - src-tauri/icons/icon.ico   16–256 px (Windows)
// - src-tauri/icons/icon.icns  16–1024 px con la retícula de íconos de macOS
// - docs/brand/gryphus-icon.svg  el ícono en vectores (README, web)
//
// Cada tamaño se dibuja desde el vector, no se reduce de uno grande. A 48 px o menos
// se usa gryphus-mark-small.svg, que no cierra los anillos de los nodos.

import AppKit

let fm = FileManager.default
let root = fm.currentDirectoryPath
func path(_ p: String) -> String { root + "/" + p }

/// Fondo del ícono sobre un lienzo de 1024: un cuadrado redondeado de `1024 - 2 * inset`.
struct Tile { let inset: Double; let radius: Double; let border: Double }
/// Windows y Linux: el cuadrado ocupa casi todo el lienzo.
let fullTile = Tile(inset: 32, radius: 212, border: 6)
/// macOS: 824 px de cuadrado y 100 de margen, como los demás íconos del Dock.
let macTile = Tile(inset: 100, radius: 185, border: 5)

/// Interior de un SVG (lo que va entre `<svg …>` y `</svg>`).
func inner(of file: String) -> String {
    guard let s = try? String(contentsOfFile: path(file), encoding: .utf8),
          let start = s.range(of: "<svg"),
          let open = s.range(of: ">", range: start.upperBound..<s.endIndex),
          let close = s.range(of: "</svg>", options: .backwards)
    else { fatalError("No se pudo leer \(file). Ejecuta el script desde la raíz del repo.") }
    return String(s[open.upperBound..<close.lowerBound])
}

let mark = inner(of: "docs/brand/gryphus-mark.svg")
let markSmall = inner(of: "docs/brand/gryphus-mark-small.svg")

func iconSVG(_ tile: Tile, small: Bool) -> String {
    let size = 1024 - 2 * tile.inset
    // El símbolo es más grande a tamaños pequeños para que se siga leyendo.
    let markSize = size * (small ? 0.70 : 0.59)
    let offset = 512 - markSize / 2
    let b = tile.border
    return """
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
      <rect x="\(tile.inset + b / 2)" y="\(tile.inset + b / 2)" width="\(size - b)" height="\(size - b)" rx="\(tile.radius - b / 2)" fill="#1b1e24" stroke="#2a2e37" stroke-width="\(b)"/>
      <g transform="translate(\(offset) \(offset)) scale(\(markSize / 64))">\(small ? markSmall : mark)</g>
    </svg>

    """
}

/// Dibuja el SVG a `px` × `px` y devuelve el PNG (RGBA).
func png(_ svg: String, _ px: Int) -> Data {
    let tmp = NSTemporaryDirectory() + "gryphus-icon-\(UUID().uuidString).svg"
    try! svg.write(toFile: tmp, atomically: true, encoding: .utf8)
    defer { try? fm.removeItem(atPath: tmp) }
    guard let image = NSImage(contentsOf: URL(fileURLWithPath: tmp)) else {
        fatalError("Esta versión de macOS no lee SVG con NSImage.")
    }
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    rep.size = NSSize(width: px, height: px)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    image.draw(in: NSRect(x: 0, y: 0, width: px, height: px))
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

func icon(_ tile: Tile, _ px: Int) -> Data { png(iconSVG(tile, small: px <= 48), px) }

/// Archivo .ico con cada tamaño guardado como PNG (Windows Vista y posteriores).
func ico(_ sizes: [Int]) -> Data {
    let images = sizes.map { ($0, icon(fullTile, $0)) }
    var d = Data()
    func u16(_ v: Int) { withUnsafeBytes(of: UInt16(v).littleEndian) { d.append(contentsOf: $0) } }
    func u32(_ v: Int) { withUnsafeBytes(of: UInt32(v).littleEndian) { d.append(contentsOf: $0) } }
    u16(0); u16(1); u16(images.count)
    var offset = 6 + 16 * images.count
    for (px, data) in images {
        let side = UInt8(px >= 256 ? 0 : px) // 0 significa 256
        d.append(contentsOf: [side, side, 0, 0])
        u16(1); u16(32); u32(data.count); u32(offset)
        offset += data.count
    }
    for (_, data) in images { d.append(data) }
    return d
}

func write(_ data: Data, _ file: String) {
    try! data.write(to: URL(fileURLWithPath: path(file)))
    print("escrito \(file)")
}

write(Data(("<!-- Generado por docs/brand/render-icons.swift: no editar a mano. -->\n"
    + iconSVG(fullTile, small: false)).utf8), "docs/brand/gryphus-icon.svg")
write(icon(fullTile, 256), "src-tauri/icons/icon.png")
write(ico([16, 24, 32, 48, 64, 128, 256]), "src-tauri/icons/icon.ico")

let iconset = NSTemporaryDirectory() + "gryphus-\(UUID().uuidString).iconset"
try! fm.createDirectory(atPath: iconset, withIntermediateDirectories: true)
defer { try? fm.removeItem(atPath: iconset) }
for (name, px) in [
    ("16x16", 16), ("16x16@2x", 32), ("32x32", 32), ("32x32@2x", 64),
    ("128x128", 128), ("128x128@2x", 256), ("256x256", 256), ("256x256@2x", 512),
    ("512x512", 512), ("512x512@2x", 1024),
] {
    try! icon(macTile, px).write(to: URL(fileURLWithPath: "\(iconset)/icon_\(name).png"))
}
let iconutil = Process()
iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconset, "-o", path("src-tauri/icons/icon.icns")]
try! iconutil.run()
iconutil.waitUntilExit()
guard iconutil.terminationStatus == 0 else { fatalError("iconutil falló") }
print("escrito src-tauri/icons/icon.icns")
