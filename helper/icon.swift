// Stamps an account's colour and letter on an app icon.
// Usage: twiins-icon-badge <source.icns> <output.icns> <colour> <letter>
import AppKit

let fills: [String: (fill: UInt32, darkText: Bool)] = [
    "blue": (0x2e8bff, false), "orange": (0xff7a1a, true), "green": (0x12b886, true),
    "purple": (0x8b5cf6, false), "red": (0xf0447c, false), "yellow": (0xf2b01e, true),
]

func colour(_ hex: UInt32) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16 & 0xff) / 255, green: CGFloat(hex >> 8 & 0xff) / 255, blue: CGFloat(hex & 0xff) / 255, alpha: 1)
}

func iconutil(_ arguments: [String]) {
    let task = Process()
    task.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
    task.arguments = arguments
    try! task.run()
    task.waitUntilExit()
    if task.terminationStatus != 0 { exit(1) }
}

func badge(_ png: URL, fill: NSColor, darkText: Bool, letter: String) {
    guard let source = NSImage(contentsOf: png), let original = NSBitmapImageRep(data: try! Data(contentsOf: png)) else { exit(1) }
    let width = original.pixelsWide, height = original.pixelsHigh
    let canvas = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8, samplesPerPixel: 4,
                                  hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: canvas)
    source.draw(in: NSRect(x: 0, y: 0, width: width, height: height))
    let size = CGFloat(width) * 0.42, margin = CGFloat(width) * 0.06
    let circle = NSRect(x: CGFloat(width) - size - margin, y: margin, width: size, height: size)
    NSColor.white.setFill()
    NSBezierPath(ovalIn: circle.insetBy(dx: -size * 0.06, dy: -size * 0.06)).fill()
    fill.setFill()
    NSBezierPath(ovalIn: circle).fill()
    let text = NSAttributedString(string: letter, attributes: [
        .font: NSFont.systemFont(ofSize: size * 0.6, weight: .bold),
        .foregroundColor: darkText ? colour(0x1a1206) : NSColor.white,
    ])
    let measured = text.size()
    text.draw(at: NSPoint(x: circle.midX - measured.width / 2, y: circle.midY - measured.height / 2))
    NSGraphicsContext.restoreGraphicsState()
    try! canvas.representation(using: .png, properties: [:])!.write(to: png)
}

let arguments = CommandLine.arguments
guard arguments.count == 5 else { exit(2) }
let style = fills[arguments[3]] ?? (0x8a8a8a, false)
let work = FileManager.default.temporaryDirectory.appendingPathComponent("twiins-icon-\(getpid())")
let iconset = work.appendingPathComponent("icon.iconset")
try? FileManager.default.removeItem(at: work)
try! FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
iconutil(["-c", "iconset", arguments[1], "-o", iconset.path])
for png in try! FileManager.default.contentsOfDirectory(at: iconset, includingPropertiesForKeys: nil) where png.pathExtension == "png" {
    badge(png, fill: colour(style.fill), darkText: style.darkText, letter: arguments[4])
}
iconutil(["-c", "icns", iconset.path, "-o", arguments[2]])
try? FileManager.default.removeItem(at: work)
