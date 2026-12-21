import SwiftUI
import WidgetKit

// MARK: - Data written by the menu bar app (src/snapshot.rs)

struct Row: Decodable {
    let utilization: Double?
    let resets_at: String?

    var resetDate: Date? { resets_at.flatMap(parseDate) }
}

struct Snapshot: Decodable {
    let fetched_at: String
    let session: Row?
    let weekly: Row?
}

private func parseDate(_ s: String) -> Date? {
    let f = ISO8601DateFormatter()
    f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    if let d = f.date(from: s) { return d }
    f.formatOptions = [.withInternetDateTime]
    return f.date(from: s)
}

enum Store {
    /// The sandbox rewrites HOME to the extension's container, so ask for the real one.
    private static var realHome: String {
        getpwuid(getuid()).map { String(cString: $0.pointee.pw_dir) } ?? NSHomeDirectory()
    }

    static func load() -> Snapshot? {
        let url = URL(fileURLWithPath: realHome + "/Library/Application Support/claude-meter/usage.json")
        guard let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(Snapshot.self, from: data)
    }
}

// MARK: - Timeline

struct UsageEntry: TimelineEntry {
    let date: Date
    let snapshot: Snapshot?

    var fetchedAt: Date? { snapshot.flatMap { parseDate($0.fetched_at) } }
    /// The app refreshes every 2 minutes by default; much older than that means it isn't running.
    var isStale: Bool { fetchedAt.map { date.timeIntervalSince($0) > 15 * 60 } ?? true }
}

struct Provider: TimelineProvider {
    func placeholder(in context: Context) -> UsageEntry { sample }

    func getSnapshot(in context: Context, completion: @escaping (UsageEntry) -> Void) {
        completion(context.isPreview ? sample : UsageEntry(date: Date(), snapshot: Store.load()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<UsageEntry>) -> Void) {
        let now = Date()
        // WidgetKit rations reloads, so this is a request, not a promise.
        completion(Timeline(entries: [UsageEntry(date: now, snapshot: Store.load())],
                            policy: .after(now.addingTimeInterval(5 * 60))))
    }

    private var sample: UsageEntry {
        let now = Date()
        let iso = ISO8601DateFormatter()
        return UsageEntry(date: now, snapshot: Snapshot(
            fetched_at: iso.string(from: now),
            session: Row(utilization: 35, resets_at: iso.string(from: now.addingTimeInterval(2 * 3600 + 13 * 60))),
            weekly: Row(utilization: 72, resets_at: iso.string(from: now.addingTimeInterval(3 * 86400)))))
    }
}

// MARK: - Colours: same thresholds and palettes as the menu bar

private let claudeOrange = Color(red: 0xD9 / 255, green: 0x77 / 255, blue: 0x57 / 255)

private func levelColor(_ pct: Double, dark: Bool) -> Color {
    func c(_ hex: UInt32) -> Color {
        Color(red: Double((hex >> 16) & 0xFF) / 255, green: Double((hex >> 8) & 0xFF) / 255,
              blue: Double(hex & 0xFF) / 255)
    }
    switch pct {
    case ..<50: return dark ? c(0x30D158) : c(0x34C759)
    case ..<75: return dark ? c(0xFFD60A) : c(0xB58900)
    case ..<90: return dark ? c(0xFF9F0A) : c(0xFF9500)
    default: return dark ? c(0xFF453A) : c(0xFF3B30)
    }
}

// MARK: - Views

struct LimitView: View {
    let title: String
    let row: Row?
    let big: Bool
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let pct = row?.utilization
        let color = pct.map { levelColor($0, dark: scheme == .dark) } ?? .secondary
        VStack(alignment: .leading, spacing: 3) {
            Text(title).font(.caption.weight(.medium)).foregroundStyle(.secondary)
            Text(pct.map { String(format: "%.0f%%", $0) } ?? "—")
                .font(.system(size: big ? 34 : 24, weight: .semibold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(color)
                .minimumScaleFactor(0.7)
            Bar(fraction: min(max((pct ?? 0) / 100, 0), 1), color: color)
            if let reset = row?.resetDate {
                if title == "Session" {
                    (Text("resets in ") + Text(reset, style: .relative))
                        .font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                } else {
                    Text("resets \(reset.formatted(.dateTime.day().month(.abbreviated).hour().minute()))")
                        .font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
    }
}

struct Bar: View {
    let fraction: Double
    let color: Color

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(.quaternary)
                Capsule().fill(color).frame(width: max(g.size.width * fraction, fraction > 0 ? 4 : 0))
            }
        }
        .frame(height: 6)
    }
}

struct UsageWidgetView: View {
    let entry: UsageEntry
    @Environment(\.widgetFamily) private var family

    var body: some View {
        Group {
            if let snap = entry.snapshot {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 4) {
                        Text("✳").foregroundStyle(claudeOrange)
                        Text("Claude").foregroundStyle(.secondary)
                        Spacer()
                        if entry.isStale { Text("⚠ not updating").foregroundStyle(.secondary) }
                    }
                    .font(.caption.weight(.semibold))
                    if family == .systemSmall {
                        LimitView(title: "Session", row: snap.session, big: true)
                    } else {
                        HStack(alignment: .top, spacing: 18) {
                            LimitView(title: "Session", row: snap.session, big: true)
                            LimitView(title: "Weekly", row: snap.weekly, big: true)
                        }
                    }
                    if family == .systemSmall, let weekly = snap.weekly?.utilization {
                        HStack {
                            Text("Weekly").foregroundStyle(.secondary)
                            Spacer()
                            WeeklyPct(pct: weekly)
                        }
                        .font(.caption)
                    }
                }
            } else {
                VStack(spacing: 6) {
                    Text("✳").font(.title).foregroundStyle(claudeOrange)
                    Text("Open Claude Meter").font(.caption).foregroundStyle(.secondary)
                    Text("to show your usage").font(.caption2).foregroundStyle(.tertiary)
                }
            }
        }
        .containerBackground(.fill.tertiary, for: .widget)
    }
}

struct WeeklyPct: View {
    let pct: Double
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Text(String(format: "%.0f%%", pct))
            .font(.callout.weight(.semibold)).monospacedDigit()
            .foregroundStyle(levelColor(pct, dark: scheme == .dark))
    }
}

// MARK: - Widget

struct UsageWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "ClaudeMeterWidget", provider: Provider()) { entry in
            UsageWidgetView(entry: entry)
        }
        .configurationDisplayName("Claude usage")
        .description("Session and weekly plan usage from Claude Meter.")
        .supportedFamilies([.systemSmall, .systemMedium])
    }
}

@main
struct ClaudeMeterWidgets: WidgetBundle {
    var body: some Widget { UsageWidget() }
}
