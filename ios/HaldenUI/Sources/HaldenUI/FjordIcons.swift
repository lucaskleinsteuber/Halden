import SwiftUI

/// Halden's icons (docs/DESIGN.md › Icons): 24 × 24 grid, 1.75 stroke, round caps and joins, outline
/// only. Filled are only Play, Pause, the dots of More and marks for something that is on.
///
/// Each icon is SVG path data (M, L, H, V, C, Z, absolute) plus two shorthands: `O cx cy r` for a
/// circle and `R x y w h r` for a rounded rectangle. The set is shared with Tarven; the camera's
/// icons are drawn for Halden.
public enum FjordIconSet {
    struct Glyph: Sendable {
        /// Drawn with the 1.75 stroke.
        let stroke: String
        var fill: String = ""
    }

    static let glyphs: [String: Glyph] = [
        "play": Glyph(
            stroke: "",
            fill:
                "M8 5.2 C8 4.6 8.6 4.3 9.1 4.6 L19.2 11.4 C19.6 11.7 19.6 12.3 19.2 12.6 L9.1 19.4 C8.6 19.7 8 19.4 8 18.8 Z"
        ),
        "pause": Glyph(stroke: "", fill: "R6.5 5 4 14 1.2 R13.5 5 4 14 1.2"),
        "more": Glyph(stroke: "", fill: "O5.5 12 1.7 O12 12 1.7 O18.5 12 1.7"),
        "moreCircle": Glyph(stroke: "O12 12 9", fill: "O8 12 1.2 O12 12 1.2 O16 12 1.2"),
        "playCircle": Glyph(stroke: "O12 12 9 M10 8.6 L15.4 12 L10 15.4 Z"),
        "pauseCircle": Glyph(stroke: "O12 12 9 M10 9 V15 M14 9 V15"),
        "check": Glyph(stroke: "M5 12.5 L10 17.5 L19 7"),
        "checkCircle": Glyph(stroke: "O12 12 9 M8 12.3 L11 15.3 L16.3 9.3"),
        "xmark": Glyph(stroke: "M6.5 6.5 L17.5 17.5 M17.5 6.5 L6.5 17.5"),
        "xCircle": Glyph(stroke: "O12 12 9 M9 9 L15 15 M15 9 L9 15"),
        "plus": Glyph(stroke: "M12 5 V19 M5 12 H19"),
        "minus": Glyph(stroke: "M5 12 H19"),
        "plusCircle": Glyph(stroke: "O12 12 9 M12 8 V16 M8 12 H16"),
        "minusCircle": Glyph(stroke: "O12 12 9 M8 12 H16"),
        "circle": Glyph(stroke: "O12 12 9"),
        "circleFill": Glyph(stroke: "", fill: "O12 12 9.9"),
        "radioOn": Glyph(stroke: "O12 12 9", fill: "O12 12 4.2"),
        "warning": Glyph(
            stroke:
                "M10.3 4.9 C11.1 3.6 12.9 3.6 13.7 4.9 L20.6 17 C21.4 18.3 20.4 19.9 18.9 19.9 H5.1 C3.6 19.9 2.6 18.3 3.4 17 Z M12 9.5 V13.5",
            fill: "O12 16.6 1.05"),
        "info": Glyph(stroke: "O12 12 9 M12 11 V16.5", fill: "O12 7.9 1.05"),
        "question": Glyph(
            stroke: "O12 12 9 M9.6 9.6 C9.6 8.2 10.7 7.2 12 7.2 C13.4 7.2 14.4 8.2 14.4 9.4 C14.4 11.1 12 11.4 12 13.5",
            fill: "O12 16.6 1.05"),
        "exclamationCircle": Glyph(stroke: "O12 12 9 M12 7.5 V13", fill: "O12 16.3 1.05"),
        "chevronRight": Glyph(stroke: "M9.5 5.5 L16 12 L9.5 18.5"),
        "chevronLeft": Glyph(stroke: "M14.5 5.5 L8 12 L14.5 18.5"),
        "chevronDown": Glyph(stroke: "M5.5 9.5 L12 16 L18.5 9.5"),
        "chevronUp": Glyph(stroke: "M5.5 14.5 L12 8 L18.5 14.5"),
        "chevronUpDown": Glyph(stroke: "M8 9.5 L12 5.5 L16 9.5 M8 14.5 L12 18.5 L16 14.5"),
        "arrowRight": Glyph(stroke: "M4.5 12 H19.5 M13.5 6 L19.5 12 L13.5 18"),
        "arrowLeft": Glyph(stroke: "M19.5 12 H4.5 M10.5 6 L4.5 12 L10.5 18"),
        "arrowUp": Glyph(stroke: "M12 19.5 V4.5 M6 10.5 L12 4.5 L18 10.5"),
        "arrowDown": Glyph(stroke: "M12 4.5 V19.5 M6 13.5 L12 19.5 L18 13.5"),
        "arrowUpDown": Glyph(stroke: "M8 19 V5 M4.5 8.5 L8 5 L11.5 8.5 M16 5 V19 M12.5 15.5 L16 19 L19.5 15.5"),
        "arrowRightCircle": Glyph(stroke: "O12 12 9 M7.5 12 H16 M12.5 8.5 L16 12 L12.5 15.5"),
        "download": Glyph(stroke: "O12 12 9 M12 7.5 V16 M8.5 12.5 L12 16 L15.5 12.5"),
        "share": Glyph(
            stroke:
                "M12 15 V4.5 M8 8.5 L12 4.5 L16 8.5 M5 12.5 V18 C5 19.1 5.9 20 7 20 H17 C18.1 20 19 19.1 19 18 V12.5"),
        "externalLink": Glyph(stroke: "R4.5 6.5 13 13 2 M13 4.5 H19.5 V11 M19.5 4.5 L11 13"),
        "uturnBack": Glyph(
            stroke: "M9 5.5 L4.5 10 L9 14.5 M4.5 10 H14.5 C17.3 10 19.5 12.2 19.5 15 C19.5 17.5 17.5 19.5 15 19.5 H11"),
        "uturnForward": Glyph(
            stroke: "M15 5.5 L19.5 10 L15 14.5 M19.5 10 H9.5 C6.7 10 4.5 12.2 4.5 15 C4.5 17.5 6.5 19.5 9 19.5 H13"),
        "return": Glyph(stroke: "M19.5 5.5 V11.5 C19.5 12.9 18.4 14 17 14 H5 M9 10 L5 14 L9 18"),
        "refresh": Glyph(
            stroke:
                "M19.5 12 C19.5 16.1 16.1 19.5 12 19.5 C7.9 19.5 4.5 16.1 4.5 12 C4.5 7.9 7.9 4.5 12 4.5 C14.6 4.5 16.9 5.9 18.2 7.9 M19 3.8 V8.4 H14.4"
        ),
        "counterclockwise": Glyph(
            stroke:
                "M4.5 12 C4.5 16.1 7.9 19.5 12 19.5 C16.1 19.5 19.5 16.1 19.5 12 C19.5 7.9 16.1 4.5 12 4.5 C9.4 4.5 7.1 5.9 5.8 7.9 M5 3.8 V8.4 H9.6"
        ),
        "sync": Glyph(
            stroke:
                "M18.8 8.5 C17.5 6.1 14.9 4.5 12 4.5 C7.9 4.5 4.5 7.9 4.5 12 M19.5 4.5 V8.5 H15.5 M5.2 15.5 C6.5 17.9 9.1 19.5 12 19.5 C16.1 19.5 19.5 16.1 19.5 12 M4.5 19.5 V15.5 H8.5"
        ),
        "history": Glyph(
            stroke:
                "M5 9.2 C6.2 6.4 8.9 4.5 12 4.5 C16.1 4.5 19.5 7.9 19.5 12 C19.5 16.1 16.1 19.5 12 19.5 C8.5 19.5 5.6 17.1 4.7 13.9 M4.5 5 V9.5 H9 M12 8.3 V12 L14.6 14.6"
        ),
        "expand": Glyph(stroke: "M14 4.5 H19.5 V10 M10 19.5 H4.5 V14 M19.5 4.5 L13.5 10.5 M4.5 19.5 L10.5 13.5"),
        "collapse": Glyph(stroke: "M19.5 10 H14 V4.5 M4.5 14 H10 V19.5 M14 10 L20 4 M10 14 L4 20"),
        "deleteLeft": Glyph(
            stroke:
                "M9.5 6 H19 C19.8 6 20.5 6.7 20.5 7.5 V16.5 C20.5 17.3 19.8 18 19 18 H9.5 L4 12 Z M12.5 9.5 L17 14 M17 9.5 L12.5 14"
        ),
        "house": Glyph(
            stroke:
                "M4.5 10.5 L12 4.5 L19.5 10.5 V18.5 C19.5 19.6 18.6 20.5 17.5 20.5 H6.5 C5.4 20.5 4.5 19.6 4.5 18.5 Z M9.5 20.5 V14.5 H14.5 V20.5"
        ),
        "library": Glyph(stroke: "R3.5 8 17 12 2 M6 5 H18"),
        "collection": Glyph(stroke: "M12 4 L20 8 L12 12 L4 8 Z M4 12 L12 16 L20 12 M4 16 L12 20 L20 16"),
        "collectionAdd": Glyph(stroke: "R3.5 8 13 12 2 M6 5 H14 M19.5 9 V15 M16.5 12 H22.5"),
        "person": Glyph(stroke: "O12 8.5 3.6 M5 20 C5 16.5 8 14 12 14 C16 14 19 16.5 19 20"),
        "personAdd": Glyph(
            stroke:
                "O9.5 8.5 3.3 M3.5 19.5 C3.5 16.4 6.1 14 9.5 14 C12.9 14 15.5 16.4 15.5 19.5 M18.5 9 V15 M15.5 12 H21.5"
        ),
        "people": Glyph(
            stroke:
                "O9 9 3.3 M3 19.5 C3 16.4 5.6 14 9 14 C12.4 14 15 16.4 15 19.5 M15.5 5.8 C17.3 6.1 18.6 7.4 18.6 9 C18.6 10.6 17.3 11.9 15.5 12.2 M17.3 14.3 C19.6 15 21 16.9 21 19.5"
        ),
        "personCircle": Glyph(
            stroke: "O12 12 9 O12 10 3 M6.6 18.2 C7.9 16.4 9.8 15.5 12 15.5 C14.2 15.5 16.1 16.4 17.4 18.2"),
        "sparkles": Glyph(
            stroke:
                "M11 3.5 C11.6 7.6 13.4 9.4 17.5 10 C13.4 10.6 11.6 12.4 11 16.5 C10.4 12.4 8.6 10.6 4.5 10 C8.6 9.4 10.4 7.6 11 3.5 Z M18 14.5 C18.3 16.2 18.8 16.7 20.5 17 C18.8 17.3 18.3 17.8 18 19.5 C17.7 17.8 17.2 17.3 15.5 17 C17.2 16.7 17.7 16.2 18 14.5 Z"
        ),
        "clockAdded": Glyph(stroke: "O12 12 9 M12 7.5 V12 L15 14"),
        "film": Glyph(
            stroke:
                "R3.5 4.5 17 15 2 M7.5 4.5 V19.5 M16.5 4.5 V19.5 M3.5 9.5 H7.5 M3.5 14.5 H7.5 M16.5 9.5 H20.5 M16.5 14.5 H20.5"
        ),
        "chart": Glyph(stroke: "M3.5 19.5 H20.5 M7 16.5 V12 M12 16.5 V6 M17 16.5 V9.5"),
        "search": Glyph(stroke: "O10.5 10.5 6.2 M15.2 15.2 L20 20"),
        "filter": Glyph(stroke: "M4 6.5 H20 M7 12 H17 M10 17.5 H14"),
        "hand": Glyph(
            stroke:
                "M9 12.5 V6.5 M12 11.5 V4.5 M15 11.5 V6 M18 12.5 V8.5 M18 12.5 C18 16.6 15.5 19.5 12 19.5 C8.5 19.5 6 16.8 6 13.5 V10.5 C6 9.5 7.5 9.5 9 11"
        ),
        "gear": Glyph(
            stroke:
                "M18.59 9.96 L21.08 10.49 L21.08 13.51 L18.59 14.04 L18.10 15.22 L19.49 17.35 L17.35 19.49 L15.22 18.10 L14.04 18.59 L13.51 21.08 L10.49 21.08 L9.96 18.59 L8.78 18.10 L6.65 19.49 L4.51 17.35 L5.90 15.22 L5.41 14.04 L2.92 13.51 L2.92 10.49 L5.41 9.96 L5.90 8.78 L4.51 6.65 L6.65 4.51 L8.78 5.90 L9.96 5.41 L10.49 2.92 L13.51 2.92 L14.04 5.41 L15.22 5.90 L17.35 4.51 L19.49 6.65 L18.10 8.78 Z O12 12 3"
        ),
        "sidebar": Glyph(stroke: "R3.5 4.5 17 15 2.5 M9.5 4.5 V19.5"),
        "palette": Glyph(
            stroke:
                "M12 3.5 C7.3 3.5 3.5 7.3 3.5 12 C3.5 16.7 7.3 20.5 12 20.5 C13.1 20.5 13.7 19.6 13.3 18.6 C12.8 17.4 13.6 16 14.9 16 H16.5 C18.7 16 20.5 14.2 20.5 12 C20.5 7.3 16.7 3.5 12 3.5 Z",
            fill: "O7.8 11.5 1.2 O10.2 7.8 1.2 O14.4 7.8 1.2"),
        "slider": Glyph(
            stroke:
                "M4 7 H7.5 M10.5 7 H20 O9 7 1.6 M4 12 H13.5 M16.5 12 H20 O15 12 1.6 M4 17 H6.5 M9.5 17 H20 O8 17 1.6"),
        "list": Glyph(stroke: "M9 7 H19.5 M9 12 H19.5 M9 17 H19.5", fill: "O5 7 1.1 O5 12 1.1 O5 17 1.1"),
        "grid": Glyph(stroke: "R4 4 6.5 6.5 1.5 R13.5 4 6.5 6.5 1.5 R4 13.5 6.5 6.5 1.5 R13.5 13.5 6.5 6.5 1.5"),
        "handle": Glyph(stroke: "M5.5 10 H18.5 M5.5 14 H18.5"),
        "calendar": Glyph(stroke: "R4 5.5 16 14.5 2 M4 10 H20 M8.5 3.5 V7 M15.5 3.5 V7"),
        "clock": Glyph(stroke: "O12 12 9 M12 7.5 V12 L15 14"),
        "hourglass": Glyph(
            stroke:
                "M7 4 H17 M7 20 H17 M8 4 C8 8 12 10 12 12 C12 14 8 16 8 20 M16 4 C16 8 12 10 12 12 C12 14 16 16 16 20"),
        "star": Glyph(
            stroke: "M12 4 L14.4 9 L19.8 9.6 L15.8 13.3 L16.9 18.7 L12 16 L7.1 18.7 L8.2 13.3 L4.2 9.6 L9.6 9 Z"),
        "heart": Glyph(
            stroke:
                "M12 19.5 C12 19.5 4 15 4 9.5 C4 7 6 5 8.3 5 C9.9 5 11.3 5.9 12 7.2 C12.7 5.9 14.1 5 15.7 5 C18 5 20 7 20 9.5 C20 15 12 19.5 12 19.5 Z"
        ),
        "tag": Glyph(stroke: "M4.5 4.5 H11.5 L19.5 12.5 L12.5 19.5 L4.5 11.5 Z", fill: "O8.5 8.5 1.2"),
        "bolt": Glyph(stroke: "M13 3.5 L5.5 13.5 H11.5 L10.5 20.5 L18.5 10.5 H12.5 Z"),
        "lightbulb": Glyph(
            stroke:
                "M9.5 20.5 H14.5 M9 14.6 C7.3 13.4 6.5 11.7 6.5 10 C6.5 7 9 4.5 12 4.5 C15 4.5 17.5 7 17.5 10 C17.5 11.7 16.7 13.4 15 14.6 V17.5 H9 Z"
        ),
        "photo": Glyph(stroke: "R3.5 5 17 14 2 O9 10 1.5 M3.5 16.5 L8.5 12.5 L13.5 16.5 L16 14.5 L20.5 18"),
        "link": Glyph(
            stroke:
                "M10.5 13.5 C9.4 12.4 9.4 10.6 10.5 9.5 L13 7 C14.1 5.9 15.9 5.9 17 7 C18.1 8.1 18.1 9.9 17 11 L15.8 12.2 M13.5 10.5 C14.6 11.6 14.6 13.4 13.5 14.5 L11 17 C9.9 18.1 8.1 18.1 7 17 C5.9 15.9 5.9 14.1 7 13 L8.2 11.8"
        ),
        "waveform": Glyph(stroke: "M4 10 V14 M8 7 V17 M12 4.5 V19.5 M16 8 V16 M20 10.5 V13.5"),
        "speaker": Glyph(
            stroke:
                "M4 9.5 H7.5 L12 5.5 V18.5 L7.5 14.5 H4 Z M15.5 9 C16.5 10.2 16.5 13.8 15.5 15 M18 6.5 C20.3 9 20.3 15 18 17.5"
        ),
        "speakerMute": Glyph(
            stroke: "M4 9.5 H7.5 L12 5.5 V18.5 L7.5 14.5 H4 Z M15.5 9.5 L20.5 14.5 M20.5 9.5 L15.5 14.5"),
        "moon": Glyph(
            stroke:
                "M19.5 14.5 C18.5 14.8 17.5 15 16.5 15 C12.4 15 9 11.6 9 7.5 C9 6.3 9.3 5.2 9.8 4.2 C6.7 5.2 4.5 8.1 4.5 11.5 C4.5 15.9 8.1 19.5 12.5 19.5 C15.6 19.5 18.3 17.6 19.5 14.5 Z"
        ),
        "aspect": Glyph(stroke: "R3.5 6 17 12 2 M7.5 11 V9.5 H9.5 M16.5 13 V14.5 H14.5"),
        "eye": Glyph(
            stroke:
                "M2.5 12 C4.5 7.8 8 5.5 12 5.5 C16 5.5 19.5 7.8 21.5 12 C19.5 16.2 16 18.5 12 18.5 C8 18.5 4.5 16.2 2.5 12 Z O12 12 3"
        ),
        "eyeSlash": Glyph(
            stroke:
                "M9.9 5.8 C10.6 5.6 11.3 5.5 12 5.5 C16 5.5 19.5 7.8 21.5 12 C20.9 13.3 20.1 14.4 19.2 15.3 M16.4 17.4 C15.1 18.1 13.6 18.5 12 18.5 C8 18.5 4.5 16.2 2.5 12 C3.4 10.1 4.6 8.6 6.1 7.5 M10 10 C9.4 10.5 9 11.2 9 12 C9 13.7 10.3 15 12 15 C12.8 15 13.5 14.6 14 14.1 M4 4 L20 20"
        ),
        "server": Glyph(stroke: "R4 4.5 16 6 1.5 R4 13.5 16 6 1.5", fill: "O7.5 7.5 1 O7.5 16.5 1"),
        "drive": Glyph(stroke: "R3.5 7 17 10 2 M6.5 14 H12", fill: "O17 14 1"),
        "computer": Glyph(stroke: "R3 4.5 18 12 2 M9 20 H15 M12 16.5 V20"),
        "devices": Glyph(
            stroke:
                "M15 15.5 H4.5 C3.7 15.5 3 14.8 3 14 V6.5 C3 5.7 3.7 5 4.5 5 H16 C16.8 5 17.5 5.7 17.5 6.5 V8 M1.5 18.5 H14 R17 9.5 5.5 10 1.2"
        ),
        "phone": Glyph(stroke: "R6.5 3.5 11 17 2", fill: "O12 17.5 0.9"),
        "wind": Glyph(
            stroke:
                "M3.5 9.5 H13.5 C15.2 9.5 16.3 8.4 16.3 7 C16.3 5.6 15.2 4.5 13.9 4.5 C12.8 4.5 11.9 5.2 11.6 6.1 M3.5 13 H18 C19.5 13 20.5 14 20.5 15.3 C20.5 16.6 19.5 17.5 18.3 17.5 C17.3 17.5 16.5 16.9 16.2 16 M3.5 16.5 H10.5 C11.8 16.5 12.7 17.3 12.7 18.4 C12.7 19.4 11.9 20.2 10.9 20.2"
        ),
        "window": Glyph(stroke: "R3.5 4.5 17 15 2 M3.5 8.5 H20.5"),
        "globe": Glyph(
            stroke:
                "O12 12 9 M3 12 H21 M12 3 C9.5 5.5 8.5 8.7 8.5 12 C8.5 15.3 9.5 18.5 12 21 C14.5 18.5 15.5 15.3 15.5 12 C15.5 8.7 14.5 5.5 12 3 Z"
        ),
        "compass": Glyph(stroke: "O12 12 9 M15.5 8.5 L13.5 13.5 L8.5 15.5 L10.5 10.5 Z"),
        "wifi": Glyph(
            stroke: "M3 9.5 C8 5 16 5 21 9.5 M6 12.8 C9.4 9.8 14.6 9.8 18 12.8 M9 16 C10.7 14.6 13.3 14.6 15 16",
            fill: "O12 19 1.1"),
        "wifiSlash": Glyph(
            stroke:
                "M3 9.5 C4.6 8 6.5 7 8.5 6.4 M14 6 C16.6 6.4 19 7.6 21 9.5 M6 12.8 C7.2 11.7 8.7 11 10.2 10.6 M9 16 C10.7 14.6 13.3 14.6 15 16 M4 4 L20 20",
            fill: "O12 19 1.1"),
        "power": Glyph(
            stroke:
                "M12 3.5 V11 M7 6.5 C5.2 7.9 4 10 4 12.5 C4 16.9 7.6 20.5 12 20.5 C16.4 20.5 20 16.9 20 12.5 C20 10 18.8 7.9 17 6.5"
        ),
        "lock": Glyph(stroke: "R5.5 10.5 13 9.5 2 M8.5 10.5 V8 C8.5 6 10 4.5 12 4.5 C14 4.5 15.5 6 15.5 8 V10.5"),
        "lockOpen": Glyph(stroke: "R5.5 10.5 13 9.5 2 M8.5 10.5 V8 C8.5 6 10 4.5 12 4.5 C13.6 4.5 14.9 5.5 15.3 7"),
        "shield": Glyph(stroke: "M12 3.5 L19 6.2 V11.5 C19 15.8 16.1 19 12 20.5 C7.9 19 5 15.8 5 11.5 V6.2 Z"),
        "shieldCheck": Glyph(
            stroke:
                "M12 3.5 L19 6.2 V11.5 C19 15.8 16.1 19 12 20.5 C7.9 19 5 15.8 5 11.5 V6.2 Z M9 12 L11.2 14.2 L15.2 10"),
        "shieldWarning": Glyph(
            stroke: "M12 3.5 L19 6.2 V11.5 C19 15.8 16.1 19 12 20.5 C7.9 19 5 15.8 5 11.5 V6.2 Z M12 8.5 V12.3",
            fill: "O12 15.3 1.05"),
        "key": Glyph(stroke: "O8 15.5 3.5 M10.5 13 L19.5 4 M16.5 7 L19 9.5 M14.5 9 L16.5 11"),
        "pencil": Glyph(stroke: "M15.5 4.5 L19.5 8.5 L8.5 19.5 H4.5 V15.5 Z M13 7 L17 11"),
        "trash": Glyph(
            stroke:
                "M4.5 6.5 H19.5 M9.5 6.5 V4.5 H14.5 V6.5 M6.5 6.5 L7.5 19.5 H16.5 L17.5 6.5 M10.5 10 V16 M13.5 10 V16"),
        "copy": Glyph(
            stroke:
                "R8.5 8.5 11 12 2 M15.5 5.5 V5 C15.5 4.2 14.8 3.5 14 3.5 H6 C5.2 3.5 4.5 4.2 4.5 5 V15 C4.5 15.8 5.2 16.5 6 16.5 H6.5"
        ),
        "doc": Glyph(
            stroke:
                "M6.5 3.5 H13.5 L18.5 8.5 V19 C18.5 19.8 17.8 20.5 17 20.5 H6.5 C5.7 20.5 5 19.8 5 19 V5 C5 4.2 5.7 3.5 6.5 3.5 Z M13.5 3.5 V8.5 H18.5"
        ),
        "docText": Glyph(
            stroke:
                "M6.5 3.5 H13.5 L18.5 8.5 V19 C18.5 19.8 17.8 20.5 17 20.5 H6.5 C5.7 20.5 5 19.8 5 19 V5 C5 4.2 5.7 3.5 6.5 3.5 Z M13.5 3.5 V8.5 H18.5 M8.5 12.5 H15 M8.5 16 H15"
        ),
        "folder": Glyph(
            stroke:
                "M3.5 7 C3.5 6.2 4.2 5.5 5 5.5 H9.5 L11.5 7.5 H19 C19.8 7.5 20.5 8.2 20.5 9 V17.5 C20.5 18.3 19.8 19 19 19 H5 C4.2 19 3.5 18.3 3.5 17.5 Z"
        ),
        "folderAdd": Glyph(
            stroke:
                "M3.5 7 C3.5 6.2 4.2 5.5 5 5.5 H9.5 L11.5 7.5 H19 C19.8 7.5 20.5 8.2 20.5 9 V17.5 C20.5 18.3 19.8 19 19 19 H5 C4.2 19 3.5 18.3 3.5 17.5 Z M12 10.5 V16 M9.25 13.25 H14.75"
        ),
        "box": Glyph(
            stroke: "M12 3.5 L19.5 7.5 V16.5 L12 20.5 L4.5 16.5 V7.5 Z M4.5 7.5 L12 11.5 L19.5 7.5 M12 11.5 V20.5"),
        "gauge": Glyph(stroke: "M3.5 17 C3.5 12.3 7.3 8.5 12 8.5 C16.7 8.5 20.5 12.3 20.5 17 M12 17 L15.5 12.5"),
        "wrench": Glyph(
            stroke:
                "M14.5 6.5 C14.5 4.8 15.9 3.5 17.5 3.5 C18 3.5 18.4 3.6 18.8 3.8 L16.5 6 L18 7.5 L20.2 5.2 C20.4 5.6 20.5 6 20.5 6.5 C20.5 8.2 19.2 9.5 17.5 9.5 C17.1 9.5 16.7 9.4 16.4 9.3 L7.7 18 C7 18.7 5.9 18.7 5.2 18 C4.6 17.3 4.6 16.2 5.2 15.6 L14 6.9"
        ),
        "camera": Glyph(stroke: "R3 7 18 12.5 2.5 M8 7 L9.6 4.5 H14.4 L16 7 O12 13.2 3.6"),
        "cameraFrame": Glyph(
            stroke:
                "M4 8 V5.5 C4 4.7 4.7 4 5.5 4 H8 M16 4 H18.5 C19.3 4 20 4.7 20 5.5 V8 M20 16 V18.5 C20 19.3 19.3 20 18.5 20 H16 M8 20 H5.5 C4.7 20 4 19.3 4 18.5 V16 O12 12 3.5"
        ),
        "textFrame": Glyph(
            stroke:
                "M4 8 V5.5 C4 4.7 4.7 4 5.5 4 H8 M16 4 H18.5 C19.3 4 20 4.7 20 5.5 V8 M20 16 V18.5 C20 19.3 19.3 20 18.5 20 H16 M8 20 H5.5 C4.7 20 4 19.3 4 18.5 V16 M8 9.5 H16 M8 12.5 H16 M8 15.5 H13"
        ),
        "qr": Glyph(stroke: "R4 4 6 6 1 R14 4 6 6 1 R4 14 6 6 1 M14 14 H16.5 V16.5 M20 14 V17 M14 20 H17 M20 20 V20"),
        "aperture": Glyph(
            stroke:
                "O12 12 9 M12 3 L16.6 11 M19.8 7.5 L15.2 15.5 M19.8 16.5 H10.6 M12 21 L7.4 13 M4.2 16.5 L8.8 8.5 M4.2 7.5 H13.4"
        ),
        "video": Glyph(stroke: "R3 6.5 12.5 11 2.5 M15.5 10.8 L20.5 8 V16 L15.5 13.2"),
        "live": Glyph(stroke: "O12 12 5.2 O12 12 9", fill: "O12 12 1.9"),
        "liveSlash": Glyph(
            stroke:
                "M7.6 9.2 C7.1 10 6.8 11 6.8 12 C6.8 14.9 9.1 17.2 12 17.2 C13 17.2 14 16.9 14.8 16.4 M9.6 7.4 C10.3 7 11.1 6.8 12 6.8 C14.9 6.8 17.2 9.1 17.2 12 C17.2 12.9 17 13.7 16.6 14.4 M4 4 L20 20"
        ),
        "timer": Glyph(stroke: "O12 13.5 7.5 M12 13.5 V9.5 M9.5 3 H14.5"),
        "flip": Glyph(
            stroke:
                "M4.5 10.5 C5.5 7 8.5 5 12 5 C15 5 17.5 6.5 18.8 9 M19.2 4.8 V9.2 H14.8 M19.5 13.5 C18.5 17 15.5 19 12 19 C9 19 6.5 17.5 5.2 15 M4.8 19.2 V14.8 H9.2"
        ),
        "filters": Glyph(stroke: "O12 8.8 4.8 O8.4 14.8 4.8 O15.6 14.8 4.8"),
        "exposure": Glyph(stroke: "O12 12 9 M12 7 V13 M9 10 H15 M9 16.5 H15"),
        "contrast": Glyph(stroke: "O12 12 9", fill: "M12 3 C17 3 21 7 21 12 C21 17 17 21 12 21 Z"),
        "crop": Glyph(stroke: "M7 2.5 V17 H21.5 M2.5 7 H17 V21.5"),
        "light": Glyph(
            stroke:
                "O12 12 4 M12 2.5 V5 M12 19 V21.5 M2.5 12 H5 M19 12 H21.5 M5.3 5.3 L7 7 M17 17 L18.7 18.7 M18.7 5.3 L17 7 M7 17 L5.3 18.7"
        ),
        "map": Glyph(stroke: "M3.5 6.5 L9 4 L15 6.5 L20.5 4 V17.5 L15 20 L9 17.5 L3.5 20 Z M9 4 V17.5 M15 6.5 V20"),
        "pin": Glyph(
            stroke:
                "M12 20.5 C8 16.5 5.5 13.3 5.5 10 C5.5 6.4 8.4 3.5 12 3.5 C15.6 3.5 18.5 6.4 18.5 10 C18.5 13.3 16 16.5 12 20.5 Z O12 10 2.4"
        ),
        "pinSlash": Glyph(
            stroke:
                "M7.2 6 C6.1 7.1 5.5 8.5 5.5 10 C5.5 13.3 8 16.5 12 20.5 C13.4 19.1 14.6 17.8 15.6 16.5 M10 3.8 C10.6 3.6 11.3 3.5 12 3.5 C15.6 3.5 18.5 6.4 18.5 10 C18.5 11 18.3 12 17.8 13 M4 4 L20 20"
        ),
        "heading": Glyph(stroke: "M12 3.5 L18.5 20 L12 16.5 L5.5 20 Z"),
        "heartFill": Glyph(
            stroke: "",
            fill:
                "M12 19.5 C12 19.5 4 15 4 9.5 C4 7 6 5 8.3 5 C9.9 5 11.3 5.9 12 7.2 C12.7 5.9 14.1 5 15.7 5 C18 5 20 7 20 9.5 C20 15 12 19.5 12 19.5 Z"
        ),
        "heartSlash": Glyph(
            stroke:
                "M6 5.8 C4.5 6.6 3.5 8.2 3.5 10 C3.5 14 8 17 12 20 C13.5 18.9 15.1 17.7 16.5 16.4 M9 5.2 C10.2 5.4 11.3 6.1 12 7.2 C12.9 5.8 14.4 5 16 5 C18.5 5 20.5 7.2 20.5 10 C20.5 11.2 20.1 12.3 19.4 13.3 M4 4 L20 20"
        ),
        "boltSlash": Glyph(
            stroke:
                "M9.7 7.6 L13 3.5 L12.2 9.8 H18.5 L15.8 13.4 M13.9 15.9 L10.5 20.5 L11.8 13.7 H5.5 L7.4 11 M4 4 L20 20"),
        "repeat": Glyph(
            stroke:
                "M5 11 V9.5 C5 7.8 6.3 6.5 8 6.5 H19 M16 3.5 L19 6.5 L16 9.5 M19 13 V14.5 C19 16.2 17.7 17.5 16 17.5 H5 M8 14.5 L5 17.5 L8 20.5"
        ),
        "boltAuto": Glyph(
            stroke: "M10.5 3.5 L4 13 H9 L8 20.5 L14.5 11 H9.5 Z M15.5 20.5 L18.2 13 L20.9 20.5 M16.4 18 H20"),
        "mic": Glyph(stroke: "R9 3.5 6 11 3 M5.5 11.5 C5.5 15.1 8.4 18 12 18 C15.6 18 18.5 15.1 18.5 11.5 M12 18 V21"),
        "macro": Glyph(stroke: "O12 8 2.2 O8.4 10.6 2.2 O15.6 10.6 2.2 O9.8 14.2 2.2 O14.2 14.2 2.2 M12 16.5 V21.5"),
        "portrait": Glyph(stroke: "O12 9 3.6 M5 20 C5.6 16 8.4 14.4 12 14.4 C15.6 14.4 18.4 16 19 20"),
        "personFrame": Glyph(
            stroke: "R3.5 3.5 17 17 2.5 O12 10 2.8 M6.8 20 C7.4 16.8 9.4 15.4 12 15.4 C14.6 15.4 16.6 16.8 17.2 20"),
        "pano": Glyph(stroke: "M3 6.5 C9 8.5 15 8.5 21 6.5 V17.5 C15 15.5 9 15.5 3 17.5 Z"),
        "arrowsHorizontal": Glyph(stroke: "M3.5 12 H20.5 M7.5 8 L3.5 12 L7.5 16 M16.5 8 L20.5 12 L16.5 16"),
        "arrowsVertical": Glyph(stroke: "M12 3.5 V20.5 M8 7.5 L12 3.5 L16 7.5 M8 16.5 L12 20.5 L16 16.5"),
        "arrowUpCircle": Glyph(stroke: "O12 12 9 M12 16.5 V8 M8.5 11.5 L12 8 L15.5 11.5"),
        "swap": Glyph(stroke: "M4 8.5 H19 M15 4.5 L19 8.5 L15 12.5 M20 15.5 H5 M9 11.5 L5 15.5 L9 19.5"),
        "merge": Glyph(
            stroke: "M12 20 V12 M12 12 C12 9 6 9 6 4.5 M12 12 C12 9 18 9 18 4.5 M8.5 16.5 L12 20 L15.5 16.5"),
        "record": Glyph(stroke: "O12 12 9", fill: "O12 12 4.8"),
        "shapes": Glyph(
            stroke:
                "R8.5 8.5 12 12 2 M15.5 5.5 V5 C15.5 4.2 14.8 3.5 14 3.5 H5 C4.2 3.5 3.5 4.2 3.5 5 V14 C3.5 14.8 4.2 15.5 5 15.5 H5.5"
        ),
        "slow": Glyph(stroke: "O12 12 9 M12 12 L15.5 8.5 M12 5.5 V6 M5.5 12 H6 M18.5 12 H18 M7.4 7.4 L7.8 7.8"),
        "fnumber": Glyph(
            stroke:
                "M15 4.5 C12.5 3.5 11.3 5 10.9 7.2 L8.9 17 C8.5 19.2 7.5 20.5 5.5 19.8 M7.5 10.5 H14 M16 13.5 L19.5 18 M19.5 13.5 L16 18"
        ),
        "motion": Glyph(
            stroke: "O14 5 1.8 M7 10.5 L11 8.5 L14 11 L11.5 14.5 L14 17 L13 21 M14 11 L18 12 M10.5 15.5 L8.5 18 H5"),
        "cube": Glyph(
            stroke: "M12 3.5 L19.5 7.5 V16.5 L12 20.5 L4.5 16.5 V7.5 Z M4.5 7.5 L12 11.5 L19.5 7.5 M12 11.5 V20.5"),
        "target": Glyph(stroke: "O12 12 6.5 M12 3 V8 M12 16 V21 M3 12 H8 M16 12 H21"),
        "raw": Glyph(
            stroke:
                "R3.5 5.5 17 13 2 M9.5 15.5 V9 H12.5 C13.6 9 14.5 9.8 14.5 10.8 C14.5 11.9 13.6 12.7 12.5 12.7 H9.5 M12.3 12.7 L14.5 15.5"
        ),
        "cloudSlash": Glyph(
            stroke:
                "M8.5 7 C6 7.4 4.3 8.7 4 11 C2.7 11.7 2 12.8 2 14 C2 16.2 3.8 18 6 18 H17 M12 6 C15 6 17.2 8 17.6 10.7 C19.8 10.9 21.5 12.4 21.5 14.6 C21.5 15.6 21.1 16.5 20.4 17.1 M4 4 L20 20"
        ),
        "phoneSlash": Glyph(
            stroke:
                "M7 7 V18.5 C7 19.9 8.1 21 9.5 21 H14.5 C15.9 21 17 19.9 17 18.5 V17 M8.2 3.4 C8.6 3.1 9 3 9.5 3 H14.5 C15.9 3 17 4.1 17 5.5 V13 M4 4 L20 20"
        ),
    ]

    /// SF Symbol names used in the app and the glyph that stands for each, so code shared with the
    /// system's menus keeps one name per icon.
    static let aliases: [String: String] = [
        "airplane.departure": "box",
        "arrow.clockwise": "refresh",
        "arrow.clockwise.circle": "refresh",
        "arrow.counterclockwise": "counterclockwise",
        "arrow.down": "arrowDown",
        "arrow.down.circle": "download",
        "arrow.down.circle.dotted": "download",
        "arrow.down.circle.fill": "download",
        "arrow.down.right.and.arrow.up.left": "collapse",
        "arrow.left": "arrowLeft",
        "arrow.left.and.right": "arrowsHorizontal",
        "arrow.left.arrow.right": "swap",
        "arrow.right": "arrowRight",
        "arrow.right.circle.fill": "arrowRightCircle",
        "arrow.right.doc.on.clipboard": "copy",
        "arrow.triangle.2.circlepath": "sync",
        "arrow.triangle.2.circlepath.camera": "flip",
        "arrow.triangle.merge": "merge",
        "arrow.up": "arrowUp",
        "arrow.up.and.down": "arrowsVertical",
        "arrow.up.arrow.down": "arrowUpDown",
        "arrow.up.circle": "arrowUpCircle",
        "arrow.up.circle.fill": "arrowUpCircle",
        "arrow.up.left.and.arrow.down.right": "expand",
        "arrow.up.right.square": "externalLink",
        "arrow.uturn.backward": "uturnBack",
        "arrow.uturn.forward": "uturnForward",
        "arrow.uturn.right.circle": "uturnForward",
        "aspectratio": "aspect",
        "aspectratio.fill": "aspect",
        "bolt.badge.automatic": "boltAuto",
        "bolt.fill": "bolt",
        "bolt.slash": "boltSlash",
        "camera.aperture": "aperture",
        "camera.fill": "camera",
        "camera.filters": "filters",
        "camera.macro": "macro",
        "camera.metering.center.weighted": "cameraFrame",
        "camera.rotate": "flip",
        "camera.viewfinder": "cameraFrame",
        "character.cursor.ibeam": "docText",
        "chart.bar": "chart",
        "chart.bar.fill": "chart",
        "chart.bar.xaxis": "chart",
        "checklist": "list",
        "checkmark": "check",
        "checkmark.circle": "checkCircle",
        "checkmark.circle.fill": "checkCircle",
        "checkmark.seal": "checkCircle",
        "checkmark.shield": "shieldCheck",
        "chevron.compact.left": "chevronLeft",
        "chevron.compact.right": "chevronRight",
        "chevron.down": "chevronDown",
        "chevron.left": "chevronLeft",
        "chevron.right": "chevronRight",
        "chevron.right.circle.fill": "arrowRightCircle",
        "chevron.up": "chevronUp",
        "chevron.up.chevron.down": "chevronUpDown",
        "circle.dashed": "circle",
        "circle.fill": "circleFill",
        "circle.inset.filled": "radioOn",
        "circle.lefthalf.filled": "contrast",
        "clock.arrow.circlepath": "history",
        "clock.fill": "clock",
        "delete.left": "deleteLeft",
        "desktopcomputer": "computer",
        "display": "computer",
        "doc.badge.arrow.up": "doc",
        "doc.badge.ellipsis": "doc",
        "doc.badge.gearshape": "doc",
        "doc.on.doc": "copy",
        "doc.text": "docText",
        "doc.text.magnifyingglass": "search",
        "doc.text.viewfinder": "textFrame",
        "doc.zipper": "doc",
        "ellipsis": "more",
        "ellipsis.circle": "moreCircle",
        "equal": "handle",
        "exclamationmark": "exclamationCircle",
        "exclamationmark.arrow.triangle.2.circlepath": "sync",
        "exclamationmark.circle": "exclamationCircle",
        "exclamationmark.magnifyingglass": "search",
        "exclamationmark.octagon.fill": "exclamationCircle",
        "exclamationmark.shield": "shieldWarning",
        "exclamationmark.triangle": "warning",
        "exclamationmark.triangle.fill": "warning",
        "externaldrive": "drive",
        "externaldrive.badge.checkmark": "drive",
        "externaldrive.badge.exclamationmark": "drive",
        "externaldrive.badge.xmark": "drive",
        "externaldrive.connected.to.line.below": "drive",
        "externaldrive.fill": "drive",
        "externaldrive.fill.badge.plus": "drive",
        "eye.slash": "eyeSlash",
        "f.cursive": "fnumber",
        "f.cursive.circle": "fnumber",
        "f.cursive.circle.fill": "fnumber",
        "figure.and.child.holdinghands": "people",
        "figure.run": "motion",
        "film.fill": "film",
        "film.stack": "library",
        "flashlight.off.fill": "lightbulb",
        "flashlight.on.fill": "lightbulb",
        "folder.badge.plus": "folderAdd",
        "folder.badge.questionmark": "folder",
        "folder.fill": "folder",
        "gauge.with.dots.needle.50percent": "gauge",
        "gauge.with.needle": "gauge",
        "gearshape": "gear",
        "gearshape.fill": "gear",
        "gobackward": "counterclockwise",
        "goforward": "refresh",
        "hammer.fill": "wrench",
        "hand.point.up.left": "hand",
        "hand.raised.fill": "hand",
        "heart.fill": "heartFill",
        "heart.slash": "heartSlash",
        "heart.text.square": "heart",
        "house.fill": "house",
        "house.lodge.fill": "house",
        "icloud.slash": "cloudSlash",
        "info.circle": "info",
        "internaldrive": "drive",
        "ipad.badge.checkmark": "phone",
        "iphone.badge.checkmark": "phone",
        "iphone.slash": "phoneSlash",
        "key.fill": "key",
        "laptopcomputer.and.iphone": "devices",
        "largecircle.fill.circle": "radioOn",
        "line.3.horizontal.decrease": "filter",
        "line.3.horizontal.decrease.circle": "filter",
        "line.3.horizontal.decrease.circle.fill": "filter",
        "list.and.film": "list",
        "list.bullet": "list",
        "list.bullet.rectangle": "list",
        "livephoto": "live",
        "livephoto.slash": "liveSlash",
        "location": "compass",
        "location.north.fill": "heading",
        "lock.fill": "lock",
        "lock.open": "lockOpen",
        "lock.shield": "shield",
        "macstudio.fill": "computer",
        "macwindow": "window",
        "macwindow.badge.plus": "window",
        "magnifyingglass": "search",
        "mappin": "pin",
        "mappin.and.ellipse": "pin",
        "mappin.circle": "pin",
        "mappin.circle.fill": "pin",
        "mappin.slash": "pinSlash",
        "mic.fill": "mic",
        "minus.circle": "minusCircle",
        "minus.circle.fill": "minusCircle",
        "moon.fill": "moon",
        "moon.stars": "moon",
        "moon.stars.fill": "moon",
        "moon.zzz": "moon",
        "moon.zzz.fill": "moon",
        "network": "globe",
        "network.slash": "wifiSlash",
        "paintpalette": "palette",
        "pano.badge.play": "pano",
        "pause.circle": "pauseCircle",
        "pause.circle.fill": "pauseCircle",
        "pause.fill": "pause",
        "person.2": "people",
        "person.2.circle": "people",
        "person.2.fill": "people",
        "person.and.background.dotted": "personFrame",
        "person.badge.key": "person",
        "person.badge.plus": "personAdd",
        "person.crop.circle": "personCircle",
        "person.crop.circle.badge.questionmark": "personCircle",
        "person.crop.circle.fill": "personCircle",
        "person.crop.rectangle": "personFrame",
        "person.crop.square": "personFrame",
        "person.fill": "person",
        "photo.fill": "photo",
        "photo.on.rectangle": "photo",
        "photo.stack": "photo",
        "play.circle": "playCircle",
        "play.circle.fill": "playCircle",
        "play.fill": "play",
        "plus.circle": "plusCircle",
        "plus.circle.fill": "plusCircle",
        "plus.rectangle.on.rectangle": "collectionAdd",
        "plusminus": "exposure",
        "plusminus.circle": "exposure",
        "qrcode": "qr",
        "qrcode.viewfinder": "qr",
        "questionmark.circle": "question",
        "questionmark.document": "question",
        "questionmark.folder": "question",
        "r.square": "raw",
        "record.circle": "record",
        "rectangle.2.swap": "swap",
        "rectangle.and.text.magnifyingglass": "search",
        "rectangle.stack": "library",
        "rectangle.stack.badge.plus": "collectionAdd",
        "rectangle.stack.fill": "library",
        "rotate.right": "refresh",
        "safari": "compass",
        "safari.fill": "compass",
        "scope": "target",
        "selfie": "portrait",
        "server.rack": "server",
        "shippingbox": "box",
        "shippingbox.and.arrow.backward": "box",
        "sidebar.left": "sidebar",
        "slider.horizontal.3": "slider",
        "slider.horizontal.below.rectangle": "slider",
        "slowmo": "slow",
        "sparkle": "sparkles",
        "sparkles.rectangle.stack": "sparkles",
        "sparkles.square.filled.on.square": "sparkles",
        "speaker.slash.fill": "speakerMute",
        "speaker.wave.2.fill": "speaker",
        "speedometer": "gauge",
        "square.and.arrow.down": "download",
        "square.and.arrow.up": "share",
        "square.grid.2x2": "grid",
        "square.grid.2x2.fill": "grid",
        "square.on.square": "shapes",
        "square.stack": "library",
        "square.stack.3d.down.right": "collection",
        "square.stack.3d.up": "collection",
        "square.stack.3d.up.fill": "collection",
        "square.stack.3d.up.slash": "collection",
        "square.stack.fill": "library",
        "star.fill": "star",
        "star.slash": "star",
        "stopwatch": "timer",
        "sun.max": "light",
        "sun.max.fill": "light",
        "text.alignleft": "list",
        "text.badge.star": "star",
        "text.magnifyingglass": "search",
        "text.viewfinder": "textFrame",
        "textformat": "docText",
        "timelapse": "slow",
        "video.fill": "video",
        "view.3d": "cube",
        "wand.and.rays": "sparkles",
        "wand.and.stars": "sparkles",
        "waveform.and.mic": "mic",
        "waveform.badge.mic": "waveform",
        "wifi.exclamationmark": "wifiSlash",
        "wifi.slash": "wifiSlash",
        "wrench.and.screwdriver": "wrench",
        "xmark.circle": "xCircle",
        "xmark.circle.fill": "xCircle",
        "xmark.octagon": "exclamationCircle",
        "xmark.octagon.fill": "exclamationCircle",
    ]

    static func glyph(for name: String) -> Glyph? { glyphs[aliases[name] ?? name] }

    /// Whether an icon is drawn for this name (otherwise the SF Symbol is shown).
    public static func contains(_ name: String) -> Bool { glyph(for: name) != nil }
}

/// An icon as large as the text around it (`.font(…)`), or a square of `size` points. A name
/// without a drawn icon shows the SF Symbol, so a missing one never leaves a gap.
public struct FjordIcon: View {
    let name: String
    let size: CGFloat?

    nonisolated public init(_ name: String, size: CGFloat? = nil) {
        self.name = name
        self.size = size
    }

    public var body: some View {
        if let glyph = FjordIconSet.glyph(for: name) {
            if let size {
                FjordGlyph(glyph: glyph).frame(width: size, height: size)
            } else {
                FontSquare {
                    Text(verbatim: "X").hidden()
                    FjordGlyph(glyph: glyph)
                }
                .accessibilityHidden(true)
            }
        } else {
            // Tests and debug builds stop here, so a name without an icon is noticed.
            let _ = assertionFailure("No Halden icon for \(name)")
            Image(systemName: name).font(size.map { .system(size: $0 * 0.8) })
        }
    }
}

/// Makes its second view a square as tall as one line of the first (hidden) text.
private struct FontSquare: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let side = subviews.first?.sizeThatFits(.unspecified).height ?? 18
        return CGSize(width: side, height: side)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let side = min(bounds.width, bounds.height)
        for (index, subview) in subviews.enumerated() {
            subview.place(
                at: CGPoint(x: bounds.midX, y: bounds.midY), anchor: .center,
                proposal: index == 0 ? .unspecified : ProposedViewSize(width: side, height: side))
        }
    }
}

private struct FjordGlyph: View {
    let glyph: FjordIconSet.Glyph

    var body: some View {
        ZStack {
            if !glyph.stroke.isEmpty { FjordStroke(data: glyph.stroke) }
            if !glyph.fill.isEmpty { FjordIconPath(data: glyph.fill).fill() }
        }
        .accessibilityHidden(true)
    }
}

/// The stroked part, with a line as thick as the icon's size asks for.
private struct FjordStroke: Shape {
    let data: String
    func path(in rect: CGRect) -> Path {
        FjordIconPath(data: data).path(in: rect).strokedPath(
            StrokeStyle(lineWidth: 1.75 * min(rect.width, rect.height) / 24, lineCap: .round, lineJoin: .round))
    }
}

/// Reads the icon path data on the 24 grid and scales it to the rect.
struct FjordIconPath: Shape {
    let data: String

    func path(in rect: CGRect) -> Path {
        let scale = min(rect.width, rect.height) / 24
        let origin = CGPoint(
            x: rect.midX - 12 * scale, y: rect.midY - 12 * scale)
        func point(_ x: Double, _ y: Double) -> CGPoint {
            CGPoint(x: origin.x + x * scale, y: origin.y + y * scale)
        }
        var path = Path()
        let tokens = Self.tokens(data)
        var index = 0
        var command: Character = "M"
        var current = CGPoint.zero
        func number() -> Double {
            defer { index += 1 }
            return index < tokens.count ? Double(tokens[index]) ?? 0 : 0
        }
        while index < tokens.count {
            if let first = tokens[index].first, first.isLetter {
                command = first
                index += 1
            }
            switch command {
            case "M":
                let (x, y) = (number(), number())
                path.move(to: point(x, y))
                current = CGPoint(x: x, y: y)
                command = "L"
            case "L":
                let (x, y) = (number(), number())
                path.addLine(to: point(x, y))
                current = CGPoint(x: x, y: y)
            case "H":
                let x = number()
                path.addLine(to: point(x, current.y))
                current.x = x
            case "V":
                let y = number()
                path.addLine(to: point(current.x, y))
                current.y = y
            case "C":
                let (x1, y1, x2, y2, x, y) = (number(), number(), number(), number(), number(), number())
                path.addCurve(to: point(x, y), control1: point(x1, y1), control2: point(x2, y2))
                current = CGPoint(x: x, y: y)
            case "Z":
                path.closeSubpath()
            case "O":
                let (cx, cy, r) = (number(), number(), number())
                path.addEllipse(
                    in: CGRect(
                        x: origin.x + (cx - r) * scale, y: origin.y + (cy - r) * scale,
                        width: 2 * r * scale, height: 2 * r * scale))
            case "R":
                let (x, y, w, h, r) = (number(), number(), number(), number(), number())
                path.addRoundedRect(
                    in: CGRect(
                        x: origin.x + x * scale, y: origin.y + y * scale, width: w * scale,
                        height: h * scale),
                    cornerSize: CGSize(width: r * scale, height: r * scale), style: .continuous)
            default:
                index += 1
            }
        }
        return path
    }

    /// Splits "M8 5.2 C8 4.6" into ["M", "8", "5.2", "C", "8", "4.6"].
    static func tokens(_ data: String) -> [String] {
        var tokens: [String] = []
        var current = ""
        for character in data {
            if character.isLetter {
                if !current.isEmpty { tokens.append(current) }
                tokens.append(String(character))
                current = ""
            } else if character == " " || character == "," {
                if !current.isEmpty { tokens.append(current) }
                current = ""
            } else {
                current.append(character)
            }
        }
        if !current.isEmpty { tokens.append(current) }
        return tokens
    }
}

extension Label where Title == Text, Icon == FjordIcon {
    /// A label with a Halden icon. Menus keep `systemImage:`, because the system draws those.
    nonisolated public init(_ title: String, fjordIcon name: String) {
        self.init {
            Text(title)
        } icon: {
            FjordIcon(name)
        }
    }
}

#if canImport(UIKit) && !os(watchOS)
    import UIKit

    extension UIImage {
        /// The icon as a template image, for UIKit cells and bars.
        public static func fjord(_ name: String, size: CGFloat = 24) -> UIImage? {
            guard let glyph = FjordIconSet.glyph(for: name) else { return UIImage(systemName: name) }
            let rect = CGRect(x: 0, y: 0, width: size, height: size)
            return UIGraphicsImageRenderer(bounds: rect).image { context in
                let canvas = context.cgContext
                canvas.addPath(FjordStroke(data: glyph.stroke).path(in: rect).cgPath)
                canvas.fillPath()
                canvas.addPath(FjordIconPath(data: glyph.fill).path(in: rect).cgPath)
                canvas.fillPath()
            }.withRenderingMode(.alwaysTemplate)
        }
    }
#endif
