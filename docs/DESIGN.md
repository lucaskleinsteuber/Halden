# Halden's design

How Halden looks and behaves on the iPhone, its extensions, the Apple Watch and the Mac. Read it
before working on screens, icons or words. It is the design language of Halden's sister project
Tarven, made to fit a camera and a photo library. Where the code disagrees with it, this document
wins. Agreed with the owner on 23.12.2026.

The code is `ios/HaldenUI`: colours (`FjordColor`), theme, accent and corners (`FjordAppearance`),
type (`FjordType`), icons (`FjordIcons`) and controls (`FjordControls`). Screens use these and never
write a colour, a font or a corner radius of their own.

## Character

Slate rock, fjord water, snow, a lit window in the polar night. Four principles decide what this
document doesn't cover:

1. **The photos carry the colour; the interface stays quiet.** Calm surfaces, plain text.
2. **One accent, used sparingly**, for what is chosen, switched on or the main action.
3. **Every detail carries information.** No gradients or glow for decoration, no boxes around
   everything, no capital labels.
4. **The same on every device.** Only what the system draws itself (menus, share sheets, window
   buttons, keyboards) stays native.

## Colour

| Token | Dark (default) | Light | Use |
|---|---|---|---|
| `text` | `#E6EDF2` | `#1E2A33` | Titles, text, main icons |
| `textMuted` | `#A3B3BF` | `#51616D` | Explanations, counts, quiet icons, placeholders |
| `window` | `#1C262E` | `#FBFCFD` | Pages, sheets, panels |
| `sidebar` | `#151E25` | `#DCE5EB` | The Mac's sidebar |
| `field` | `#26333D` | `#EEF2F5` | Fields, secondary buttons, segmented tracks, the tab bar |
| `line` | white, 12 % | `#1E2A33`, 15 % | 1 px lines (24 % with Increase Contrast) |
| `hover` | white, 6 % | `#1E2A33`, 6 % | The pointer over a row (Mac) |
| `controlOff` | `#7E8E9A` | `#7E8E9A` | A switch that is off |
| `accent` | `#1F6F8B` | `#1F6F8B` | Fills: what is chosen or on, the main button |
| `onAccent` | white | white | Text and icons on `accent` |
| `accentText` | `#79A9B9` | `#1F6F8B` | The accent as text, icon, outline or slider |
| `danger`, `dangerText` | `#B5352C`, `#E07A70` | `#B5352C`, `#B5352C` | Deleting for good; errors |
| `warningText` | `#D9A441` | `#775A24` | Warnings |
| `scrim` | `#070F18` | `#070F18` | Under text and icons on a photo |
| `camera` | `#0B1116` | `#0B1116` | Around the camera's picture |
| `record` | `#C8463C` | `#C8463C` | Recording, and nothing else |

- Text keeps at least 5:1 against the surface it stands on. `accent` itself is never text on dark.
- The accent is a setting: Fjord blue (default), Cloudberry `#AF5D0E`, Moss `#4F7A3A`, Heather
  `#7A4F9E`, Cabin red `#B5352C`, Slate `#566673`. `accentText` and `onAccent` are computed from it.
- A state is never shown by colour alone: a chosen photo gets a check, a favourite a heart, an
  error an icon and words.

## Type

Schibsted Grotesk in 400 (text) and 500 (titles, emphasis), nothing bolder. JetBrains Mono only
for codes, fingerprints, addresses, paths and logs. Both are SIL OFL 1.1 (`docs/licenses/`) and ship
in the app.

| Role | iPhone | Mac |
|---|---|---|
| Page title (500) | 28 | 24 |
| Section (500) | 20 | 20 |
| Body, rows, buttons | 17 | 15 |
| Explanations, values | 15 | 13 |
| Small: tab names, times on photos | 13 | 13 |

Nothing is smaller than 13. Everything grows with Dynamic Type except the camera's round buttons.
Sentence case everywhere; counts and times that change in place use tabular figures.

## Layout

- Spacing 4, 8, 12, 16, 24, 32, 48. Page margin 20 on the iPhone, 24 on the Mac.
- Touch targets at least 44 × 44, rows at least 34 high on the Mac.
- Corners are a setting; what a shape is decides its radius:

| | Square | Sharp | Medium (default) | Round |
|---|---|---|---|---|
| Sheets, panels | 0 | 4 | 12 | 20 |
| Album covers, single pictures | 0 | 3 | 10 | 17 |
| Buttons, fields, choices | 0 | 2 | 6 | 10 |

- The photo grid has no corners and 2 px gaps. Switches, the shutter, lens buttons, the tab bar and
  portraits of people are always round.
- Surfaces are flat, with a 1 px `line` where two meet. No shadows of our own.

## Icons

24 × 24 grid, 1.75 px stroke, round ends, outline only. Filled are only Play, Pause, the dots of
More and marks for something that is on (a favourite's heart). One colour: `text`, `textMuted`, or
white on a photo. Menus the system draws keep SF Symbols. A test makes sure every symbol the app
names has an icon.

## App icon

Halden's aperture: six white blades on slate `#1C262E`, 57 % of the tile wide, flat.
`ios/Icon/make_icon.py` makes it. The accent never fills the icon.

## Controls

- **Buttons**: primary (accent), secondary (field with a line), destructive (only in the
  confirmation of a permanent deletion). At most one primary button per view. The label says what
  happens: "Create album", not "OK".
- **Pressed** dims; nothing scales or bounces. **Disabled** is 45 % and the reason stands nearby.
- **Switch, segmented choice, slider**: flat, from `FjordControls`. A slider whose value goes both
  ways fills from the middle.
- **Settings**: rows with a line between them, never boxes. Every setting has one sentence that
  says what it does. Changes apply at once.
- **Empty pages** say what is missing and what to do, with at most one button.

## The camera

- Always dark, whatever the theme. The arrangement stays: controls on top, the picture, lens
  buttons on its lower edge, modes, shutter, tab bar.
- What is on or chosen is `accentText` or filled with `accent`, never yellow. Red means recording.
- One field of controls is open at a time, over the picture above the lens buttons. Manual values
  are one of its entries. A tap on the picture closes it.
- Goals on an iPhone 15: opening, changing the mode, turning the camera round and the thumbnail
  after the shutter in 200 ms each, the next photo after 150 ms. Settings › Camera Timings shows the
  real values. No transition may hide waiting.

## Motion

120 to 180 ms, ease-out, only opacity and small movements; pages at most 240 ms. No springs.
Nothing moves by itself. With Reduce Motion a short cross-fade.

## Words

English, short, active, no exclamation marks. Name things as people know them (photo, album, place),
not as the server stores them. The same action has the same word everywhere.
