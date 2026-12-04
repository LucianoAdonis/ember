import SwiftUI

@main
struct CinderApp: App {
    @State private var store = ModelStore()
    @State private var session = ChatSession()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(store)
                .environment(session)
        }
    }
}

struct RootView: View {
    @Environment(ModelStore.self) private var store
    @Environment(ChatSession.self) private var session
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        TabView {
            NavigationStack { ChatView() }
                .tabItem { Label("Chat", systemImage: "bubble.left.and.bubble.right") }
            NavigationStack { ModelsView() }
                .tabItem { Label("Models", systemImage: "shippingbox") }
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
            Text(session.lastError ?? store.lastError ?? "")
        }
    }

    private var errorBinding: Binding<Bool> {
        Binding(
            get: { session.lastError != nil || store.lastError != nil },
            set: { if !$0 { session.lastError = nil; store.lastError = nil } }
        )
    }
}
