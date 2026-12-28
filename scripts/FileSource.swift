import AppKit

final class Source: NSView, NSDraggingSource {
    var selection = ""
    let data = URL(fileURLWithPath: CommandLine.arguments[1])

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func draw(_ rect: NSRect) {
        NSColor.windowBackgroundColor.setFill()
        bounds.fill()
        for (label,y) in [("INI + L2C",72),("L5",21)] {
            (label as NSString).draw(at: NSPoint(x: 20, y: y), withAttributes: [.foregroundColor: NSColor.labelColor])
        }
    }
    override func mouseDown(with event: NSEvent) {
        selection = event.locationInWindow.y > bounds.midY ? "pair" : "single"
    }
    override func mouseDragged(with event: NSEvent) {
        let files = selection == "pair" ? ["实测界面 L2C.ini","实测界面 L2C.dat"] : ["文件 L5.dat"]
        let items: [NSDraggingItem] = files.enumerated().map { i, name in
            let url = data.appendingPathComponent(name)
            precondition(FileManager.default.fileExists(atPath: url.path))
            let item = NSDraggingItem(pasteboardWriter: url as NSURL)
            let point = event.locationInWindow
            item.setDraggingFrame(NSRect(x: point.x-12+CGFloat(i*10),y: point.y-12,width: 24,height: 24),
                                  contents: NSWorkspace.shared.icon(forFile: url.path))
            return item
        }
        beginDraggingSession(with: items,event: event,source: self)
    }
    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        return .copy
    }
    func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) {
        window?.title = (operation == .copy ? "Copied " : "Rejected ") + selection
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.regular)
let visible = NSScreen.main!.visibleFrame
let window = NSWindow(contentRect: NSRect(x: visible.maxX-178,y: visible.minY+52,width: 164,height: 108),
                      styleMask: [.titled,.closable],backing: .buffered,defer: false)
window.title = "File source"
window.contentView = Source(frame: NSRect(x:0,y:0,width:164,height:108))
window.level = .floating
window.makeKeyAndOrderFront(nil)
app.activate(ignoringOtherApps: true)
app.run()
