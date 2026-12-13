import SwiftUI

private struct ChatTopProgressiveBlur: View {
    let height: CGFloat
    @Environment(\.accessibilityReduceTransparency) private var reduced
    @Environment(\.colorScheme) private var scheme

    private var surfaceTint: Color {
        #if os(macOS)
        Color(nsColor: .windowBackgroundColor)
        #elseif os(iOS)
        Color(uiColor: .systemBackground)
        #else
        scheme == .dark ? Color.black : Color.white
        #endif
    }

    var body: some View {
        ZStack(alignment: .top) {
            if reduced {
                surfaceTint
                    .mask {
                        LinearGradient(
                            stops: [
                                .init(color: .black.opacity(0.98), location: 0.0),
                                .init(color: .black.opacity(0.90), location: 0.56),
                                .init(color: .clear, location: 1.0),
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    }
            } else {
                Rectangle()
                    .fill(.ultraThinMaterial)
                    .mask {
                        LinearGradient(
                            stops: [
                                .init(color: .black, location: 0.0),
                                .init(color: .black, location: 0.34),
                                .init(color: .black.opacity(0.72), location: 0.58),
                                .init(color: .black.opacity(0.24), location: 0.80),
                                .init(color: .clear, location: 1.0),
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    }
                Rectangle()
                    .fill(.thinMaterial)
                    .frame(height: height * 0.72)
                    .mask {
                        LinearGradient(
                            stops: [
                                .init(color: .black, location: 0.0),
                                .init(color: .black.opacity(0.74), location: 0.44),
                                .init(color: .clear, location: 1.0),
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    }
                Rectangle()
                    .fill(.regularMaterial)
                    .frame(height: height * 0.48)
                    .mask {
                        LinearGradient(
                            stops: [
                                .init(color: .black.opacity(0.62), location: 0.0),
                                .init(color: .clear, location: 1.0),
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    }
                surfaceTint
                    .frame(height: height * 0.68)
                    .mask {
                        LinearGradient(
                            stops: [
                                .init(color: .black.opacity(scheme == .dark ? 0.42 : 0.38), location: 0.0),
                                .init(color: .black.opacity(scheme == .dark ? 0.16 : 0.12), location: 0.52),
                                .init(color: .clear, location: 1.0),
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    }
            }
        }
        .frame(maxWidth: .infinity)
        .frame(height: height)
        .allowsHitTesting(false)
    }
}

struct TopBarNativeView: View {
    let props: TopBarNativeProps
    let actions: TopBarNativeActions
    let theme: BernNativeTheme

    private var blurHeight: CGFloat {
        props.macBar ? 92 : 76
    }

    var body: some View {
        ChatTopProgressiveBlur(height: blurHeight)
            .frame(maxWidth: .infinity, alignment: .top)
    }
}
