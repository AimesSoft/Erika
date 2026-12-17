import SwiftUI

private struct ChatCard: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var reduced
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: 18, style: .continuous)
        content
            .padding(.horizontal, 15)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background {
                if reduced {
                    shape.fill(scheme == .dark ? Color(white: 0.20) : Color(white: 0.96))
                } else if #available(macOS 26, iOS 26, tvOS 26, watchOS 26, *) {
                    Color.clear.glassEffect(.regular, in: shape)
                } else {
                    shape.fill(.regularMaterial)
                }
            }
            .overlay { shape.strokeBorder(.primary.opacity(0.12), lineWidth: 0.65).allowsHitTesting(false) }
            .shadow(color: .black.opacity(0.12), radius: 6, y: 2)
    }
}

struct DockNativeView: View {
    let props: DockNativeProps
    let actions: DockNativeActions
    let theme: BernNativeTheme
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if props.approval {
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: props.heading).font(.headline)
                    ScrollView {
                        Text(verbatim: props.details)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }.frame(maxHeight: 72)
                    HStack {
                        Spacer()
                        Button(action: { actions.decline() }) {
                            Text(verbatim: props.declineLabel).foregroundStyle(Color.primary)
                        }
                        Button(action: { actions.allow() }) {
                            Text(verbatim: props.allowLabel).foregroundStyle(Color.primary)
                        }
                    }
                }.modifier(ChatCard())
            }
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 10) {
                    TextField(
                        "",
                        text: Binding(get: { props.message }, set: { actions.setMessage($0) }),
                        prompt: Text(verbatim: props.messageLabel)
                            .foregroundColor(scheme == .dark ? Color.white.opacity(0.66) : Color.secondary)
                    )
                        .textFieldStyle(.plain)
                        .foregroundStyle(scheme == .dark ? Color.white : Color.primary)
                        .onSubmit { if !props.busy && !props.message.isEmpty { actions.send() } }
                    Button(action: { if props.busy { actions.stop() } else { actions.send() } }) {
                        Image(systemName: props.busy ? "stop.fill" : "arrow.up")
                    }
                    .accessibilityLabel(props.busy ? props.stopLabel : props.sendLabel)
                    .help(props.busy ? props.stopLabel : props.sendLabel)
                    .buttonStyle(.bordered)
                    .disabled(!props.busy && props.message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                let source = props.fromLibrary ? props.libraryTitle : props.source
                if !source.isEmpty || !props.notice.isEmpty {
                    HStack {
                        if !source.isEmpty { Text(verbatim: source).lineLimit(1) }
                        Spacer()
                        Text(verbatim: props.notice).lineLimit(2)
                    }.font(.caption).foregroundStyle(Color.secondary)
                }
            }.modifier(ChatCard())
        }
        .onChange(of: props.sent) { _ in actions.setMessage("") }
    }
}
