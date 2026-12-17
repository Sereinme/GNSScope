// Rasterize the same vector artwork used by the Rune title bar and launch sequence.
// The output is a standard iconset suitable for iconutil, including Retina sizes.
import AppKit

let destination = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let artwork = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
    .deletingLastPathComponent().appendingPathComponent("assets/GNSScope.svg")
guard let source = NSImage(contentsOf: artwork) else { fatalError("Cannot open \(artwork.path)") }
source.cacheMode = .never

func icon(_ pixels: Int, from image: NSImage) -> Data {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    let context = NSGraphicsContext(bitmapImageRep: bitmap)!
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = context
    context.imageInterpolation = .high
    context.shouldAntialias = true
    image.draw(in: NSRect(x: 0, y: 0, width: pixels, height: pixels),
                from: .zero, operation: .copy, fraction: 1)
    return bitmap.representation(using: .png, properties: [:])!
}
for size in [16, 32, 128, 256, 512] {
    for factor in [1, 2] {
        let name = "icon_\(size)x\(size)" + (factor == 2 ? "@2x" : "") + ".png"
        try icon(size * factor, from: source).write(to: destination.appendingPathComponent(name))
    }
}

// Optional developer export. The translucent G is swept into view by the native animation.
if CommandLine.arguments.count >= 3 {
    let svg = try String(contentsOf: artwork, encoding: .utf8)
    let paths = svg.components(separatedBy: .newlines).filter {
        $0.contains("id=\"orbit\"") || $0.contains("id=\"fix\"")
    }
    precondition(paths.count == 2)
    let ring = String(svg[..<svg.range(of: "</defs>")!.upperBound]) + paths.joined() + "</svg>"
    guard let image = NSImage(data: Data(ring.utf8)) else { fatalError("Invalid G artwork") }
    try icon(512, from: image).write(to: URL(fileURLWithPath: CommandLine.arguments[2]))
}

// Windows Vista and later accept a table of PNG images in an ICO file.
if CommandLine.arguments.count == 4 {
    let sizes = [16, 24, 32, 48, 64, 128, 256]
    var header = Data([0, 0, 1, 0, UInt8(sizes.count), 0])
    var images = Data()
    for size in sizes {
        let png = icon(size, from: source)
        let n = UInt8(truncatingIfNeeded: size) // 0 denotes 256 px.
        header.append(contentsOf: [n, n, 0, 0, 1, 0, 32, 0])
        for number in [png.count, 6 + sizes.count * 16 + images.count] {
            withUnsafeBytes(of: UInt32(number).littleEndian) { header.append(contentsOf: $0) }
        }
        images.append(png)
    }
    try (header + images).write(to: URL(fileURLWithPath: CommandLine.arguments[3]))
}
