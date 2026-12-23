import HaldenKit
import HaldenUI
import SwiftUI

/// The search tab's field: the chosen marks (people, places, years, kinds) in front of the words,
/// and below it what the words could mean. A tap on a mark takes it away.
struct SearchField: View {
    @Binding var text: String
    @Binding var tokens: [SearchToken]
    let suggestions: [SearchSuggestion]
    let submit: () -> Void
    @FocusState private var typing: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                FjordIcon("search", size: 18).foregroundStyle(.fjord(.textMuted))
                TextField(
                    "Search", text: $text,
                    prompt: Text(tokens.isEmpty ? "Boat at sunset, a name, a place" : "and words")
                        .foregroundStyle(.fjord(.textMuted))
                )
                .focused($typing)
                .submitLabel(.search)
                .autocorrectionDisabled()
                .onSubmit(submit)
                .accessibilityIdentifier("search-field")
                if !text.isEmpty {
                    Button {
                        text = ""
                        typing = true
                    } label: {
                        FjordIcon("xmark.circle.fill", size: 18).foregroundStyle(.fjord(.textMuted))
                            .frame(width: 44, height: 44)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.fjordPlain)
                    .accessibilityLabel("Clear the words")
                    .accessibilityIdentifier("clear-search")
                    .padding(.trailing, -14)
                }
            }
            .padding(.horizontal, 14)
            .frame(minHeight: 46)
            .fjordFill(.field, .control)
            .overlay { FieldLine(active: typing) }
            .contentShape(.rect)
            .onTapGesture { typing = true }
            if !tokens.isEmpty {
                FjordFlow {
                    ForEach(tokens) { token in
                        Button {
                            tokens.removeAll { $0.id == token.id }
                        } label: {
                            HStack(spacing: 6) {
                                FjordIcon(token.symbol, size: 16)
                                Text(token.title).font(.fjord(.captionEmphasis)).lineLimit(1)
                                FjordIcon("xmark", size: 14)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
                            .fjordChoice(true)
                        }
                        .buttonStyle(.fjordPlain)
                        .accessibilityLabel("\(token.title), remove")
                        .accessibilityIdentifier("token-\(token.id)")
                    }
                }
            }
            if !suggestions.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(suggestions) { suggestion in
                            SearchChip(token: suggestion.token) {
                                tokens.append(suggestion.token)
                                text = suggestion.remainingText
                            }
                            .accessibilityIdentifier("suggest-\(suggestion.id)")
                        }
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel("Suggestions")
            }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 8)
        .background(.fjord(.window))
    }
}

/// The line around the field, in the accent while typing.
private struct FieldLine: View {
    let active: Bool
    @Environment(\.fjordCorners) private var corners

    var body: some View {
        RoundedRectangle(cornerRadius: corners.radius(.control))
            .strokeBorder(active ? .fjord(.accentText) : .fjord(.line), lineWidth: 1)
            .allowsHitTesting(false)
    }
}

/// A mark that can be added to the search.
struct SearchChip: View {
    let token: SearchToken
    let add: () -> Void

    var body: some View {
        Button(action: add) {
            HStack(spacing: 8) {
                FjordIcon(token.symbol, size: 16).foregroundStyle(.fjord(.textMuted))
                Text(token.title).font(.fjord(.caption)).lineLimit(1)
            }
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .fjordChoice(false)
        }
        .buttonStyle(.fjordPlain)
    }
}
