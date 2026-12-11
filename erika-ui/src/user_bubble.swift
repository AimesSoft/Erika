import SwiftUI

struct UserBubbleNativeView: View {
    let props: UserBubbleNativeProps
    let actions: UserBubbleNativeActions
    let theme: BernNativeTheme

    private var bubble: some View {
        Text(verbatim: props.message)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
    }

    var body: some View {
        HStack {
            Spacer(minLength: 28)
            let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
            Group {
                if #available(macOS 26, iOS 26, tvOS 26, watchOS 26, *) {
                    bubble.glassEffect(.regular, in: shape)
                } else {
                    bubble.background(.regularMaterial, in: shape)
                }
            }
            .contextMenu { Button(props.reuseLabel) { actions.reuse() } }
        }
    }
}
