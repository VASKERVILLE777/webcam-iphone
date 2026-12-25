import SwiftUI

@main
struct WebcamIphoneApp: App {
    @Environment(\.scenePhase) private var scenePhase
    @StateObject private var model = StreamModel()

    var body: some Scene {
        WindowGroup {
            ContentView(model: model)
        }
        .onChange(of: scenePhase) { phase in
            switch phase {
            case .active: model.enterForeground()
            case .background: model.enterBackground()
            default: break
            }
        }
    }
}
