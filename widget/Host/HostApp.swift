import SwiftUI

/// Widget extensions have to ship inside an app. This one does nothing: launching it
/// once makes macOS register the widget, then it quits.
@main
struct HostApp: App {
    init() {
        DispatchQueue.main.async { NSApp.terminate(nil) }
    }

    var body: some Scene {
        Settings { EmptyView() }
    }
}
