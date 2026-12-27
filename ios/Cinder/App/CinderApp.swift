import SwiftUI

@main
struct CinderApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @State private var store = ModelStore()
    @State private var session = ChatSession(transport: HTTPTransport())
    @State private var catalog = Catalog()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(store)
                .environment(session)
                .environment(catalog)
                .environment(appDelegate.downloads)
                .onAppear {
                    appDelegate.downloads.onFinished = { [store] in store.refresh() }
                }
        }
    }
}

/// Owns the download manager so a background relaunch, which comes before any
/// window, finds the session and can hand iOS its completion handler.
@MainActor
final class AppDelegate: NSObject, UIApplicationDelegate {
    let downloads = DownloadManager()

    func application(_ application: UIApplication, handleEventsForBackgroundURLSession identifier: String,
                     completionHandler: @escaping () -> Void) {
        guard identifier == DownloadManager.sessionIdentifier else { return completionHandler() }
        downloads.backgroundCompletion = completionHandler
    }
}

struct RootView: View {
    @Environment(ModelStore.self) private var store
    @Environment(ChatSession.self) private var session
    @Environment(DownloadManager.self) private var downloads
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        TabView {
            NavigationStack { ChatView() }
                .tabItem { Label("Chat", systemImage: "bubble.left.and.bubble.right") }
            NavigationStack { ModelsView() }
                .tabItem { Label("Models", systemImage: "shippingbox") }
            NavigationStack { GetModelsView() }
                .tabItem { Label("Get Models", systemImage: "arrow.down.circle") }
            NavigationStack { MetricsView() }
                .tabItem { Label("Metrics", systemImage: "gauge.with.dots.needle.33percent") }
        }
        .onChange(of: scenePhase) { _, phase in
            // Files dropped in from Finder or the Files app appear when we come back.
            if phase == .active { store.refresh() }
        }
        .alert("Something went wrong", isPresented: errorBinding) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(session.lastError ?? store.lastError ?? downloads.lastError ?? "")
        }
    }

    private var errorBinding: Binding<Bool> {
        Binding(
            get: { session.lastError != nil || store.lastError != nil || downloads.lastError != nil },
            set: { if !$0 { session.lastError = nil; store.lastError = nil; downloads.lastError = nil } }
        )
    }
}
