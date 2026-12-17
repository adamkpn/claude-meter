// Draws the claude-meter app icon (1024x1024 PNG): a Claude-orange progress
// ring at 72% around the eight-spoke asterisk (✳, U+2733) that leads the menu
// bar text, on a warm cream tile.
// Run by `make icon`: swift packaging/make-icon.swift <out.png>

import AppKit

let size = 1024
guard CommandLine.arguments.count == 2 else {
    FileHandle.standardError.write("usage: make-icon.swift <out.png>\n".data(using: .utf8)!)
    exit(2)
}
let outPath = CommandLine.arguments[1]

func rgb(_ hex: UInt32, alpha: CGFloat = 1) -> NSColor {
    NSColor(
        srgbRed: CGFloat((hex >> 16) & 0xFF) / 255,
        green: CGFloat((hex >> 8) & 0xFF) / 255,
        blue: CGFloat(hex & 0xFF) / 255,
        alpha: alpha)
}

let tileTop: UInt32 = 0xFAF6F0
let tileBottom: UInt32 = 0xEDE5DA
let orange: UInt32 = 0xD97757  // the ✳ colour in the menu bar
let progress: CGFloat = 0.72

guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size,
    bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
    colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
    let ctx = NSGraphicsContext(bitmapImageRep: rep),
    let gradient = NSGradient(starting: rgb(tileTop), ending: rgb(tileBottom))
else {
    FileHandle.standardError.write("could not create the bitmap\n".data(using: .utf8)!)
    exit(1)
}
NSGraphicsContext.current = ctx

// The macOS icon grid's 824 pt rounded square (origin bottom-left).
let tile = NSBezierPath(
    roundedRect: CGRect(x: 100, y: 100, width: 824, height: 824), xRadius: 186, yRadius: 186)
gradient.draw(in: tile, angle: -90)

func ring(from start: CGFloat, to end: CGFloat, color: NSColor, cap: NSBezierPath.LineCapStyle) {
    let p = NSBezierPath()
    p.appendArc(
        withCenter: CGPoint(x: 512, y: 512), radius: 280,
        startAngle: start, endAngle: end, clockwise: end < start)
    p.lineWidth = 92
    p.lineCapStyle = cap
    color.setStroke()
    p.stroke()
}

// Track, then the used part clockwise from 12 o'clock.
ring(from: 0, to: 360, color: rgb(0x000000, alpha: 0.08), cap: .butt)
ring(from: 90, to: 90 - progress * 360, color: rgb(orange), cap: .round)

// ✳: four round-capped strokes through the centre.
rgb(orange).setStroke()
for i in 0..<4 {
    let a = CGFloat(i) * .pi / 4
    let spoke = NSBezierPath()
    spoke.move(to: CGPoint(x: 512 + cos(a) * 120, y: 512 + sin(a) * 120))
    spoke.line(to: CGPoint(x: 512 - cos(a) * 120, y: 512 - sin(a) * 120))
    spoke.lineWidth = 54
    spoke.lineCapStyle = .round
    spoke.stroke()
}

NSGraphicsContext.current = nil
guard let png = rep.representation(using: .png, properties: [:]) else {
    FileHandle.standardError.write("could not encode the PNG\n".data(using: .utf8)!)
    exit(1)
}
do {
    try png.write(to: URL(fileURLWithPath: outPath))
} catch {
    FileHandle.standardError.write("could not write \(outPath): \(error)\n".data(using: .utf8)!)
    exit(1)
}
