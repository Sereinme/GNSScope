// Draw the application glyph at every native icon size, without a font or network dependency.
import AppKit

let destination = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
func icon(_ pixels: Int) -> Data {
    let image = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    let gfx = NSGraphicsContext(bitmapImageRep: image)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = gfx
    let cg = gfx.cgContext
    let scale = CGFloat(pixels) / 1024
    cg.scaleBy(x: scale, y: scale)
    let surface = NSBezierPath(roundedRect: NSRect(x: 96,y: 96,width: 832,height: 832), xRadius: 186, yRadius: 186)
    NSGradient(starting: NSColor(srgbRed: 0.08, green: 0.23, blue: 0.33, alpha: 1), ending: NSColor(srgbRed: 0.03, green: 0.07, blue: 0.14, alpha: 1))!.draw(in:surface,angle: -90)
    let aqua = NSColor(srgbRed: 0.32,green: 0.89,blue: 0.90,alpha: 1)
    let ice = NSColor(srgbRed: 0.84,green: 0.98,blue: 1,alpha: 1)
    aqua.withAlphaComponent(0.22).setStroke(); surface.lineWidth = 6; surface.stroke()
    func arc(_ r: CGFloat,_ a: CGFloat,_ b: CGFloat,_ w: CGFloat,_ color: NSColor){
        let p = NSBezierPath(); p.lineCapStyle = .round; p.lineWidth = w
        p.appendArc(withCenter: NSPoint(x: 512,y: 512),radius: r,startAngle: a,endAngle: b)
        color.setStroke(); p.stroke()
    }
    func line(_ x:CGFloat,_ y:CGFloat,_ u:CGFloat,_ v:CGFloat,_ width:CGFloat,_ color:NSColor){
        let p = NSBezierPath(); p.lineCapStyle = .round; p.lineWidth = width
        p.move(to: NSPoint(x:x,y:y)); p.line(to: NSPoint(x:u,y:v));color.setStroke();p.stroke()
    }
    arc(276,66,384,40,aqua); arc(154,112,370,30,ice.withAlphaComponent(0.85))
    line(512,512,761,761,38,aqua); line(172,512,292,512,32,aqua);line(512,172,512,290,32,aqua)
    ice.setFill(); NSBezierPath(ovalIn:NSRect(x:458,y:458,width:108,height:108)).fill()
    NSBezierPath(ovalIn:NSRect(x:720,y:720,width:82,height:82)).fill()
    NSGraphicsContext.restoreGraphicsState()
    return image.representation(using: .png, properties: [:])!
}
for size in [16,32,128,256,512] {
    for factor in [1,2] {
        let name = "icon_\(size)x\(size)" + (factor == 2 ? "@2x" : "") + ".png"
        try icon(size * factor).write(to: destination.appendingPathComponent(name))
    }
}
