# Pen Notes design

How the app looks and why. The code is in `src/app/theme.rs`: every colour and the lettering of the
interface come from there. The ink and the paper of the pages belong to the person writing, not to
this file.

## Overview

An Italian school exercise book: navy cover cloth along the top, a pale blue desk, white sheets with
ruled lines and a red margin, the person's own pens at the side. One look, in light, dark and e-ink.
Flat colour, thin lines, square corners. Grown-up: no faces, no stickers, nothing that looks like a
children's app.

No brand's colours, fonts or artwork are used.

## Colours

| Role | Light | Dark | E-ink | Used for |
|---|---|---|---|---|
| `desk` | `#BFD3E6` | `#141A26` | white | behind the pages and the shelf |
| `on_desk` | `#1E3368` | `#D5DEF2` | black | text on it |
| `bar` | `#2F4B8F` | `#22345F` | white | the cover cloth along the top |
| `on_bar` | `#FFFFFF` | `#EEF2FA` | black | text and icons on it |
| `sheet` | `#FFFFFF` | `#1D2433` | white | menus, cards, windows, labels |
| `fg` | `#1B1F21` | `#E8ECF5` | black | text on the sheet |
| `dim` | `#545C68` | `#A3AEC4` | `#4A4A4A` | secondary text on the sheet |
| `line` | `#1E3368` | `#4A5F92` | black | outlines |
| `accent` | `#2F4B8F` | `#9DB4EE` | black | the main action, what's picked, what's selected on a page |
| `bubble` | `#1E3368` | `#34466F` | black | short messages, the menu over a selection (white text) |
| `red` | `#C8321F` | `#F08A7C` | black | the margin's red: flags, where something is dropped, deleting, errors |

E-ink with dark mode on is the same the other way round. Red and the accent's text are moved towards
the text colour until they can be read on every surface.

Contrast, checked by a test in light, dark and e-ink: text 7:1; secondary, coloured and button text
4.5:1; the main button against its sheet 3:1; lines 4.5:1 on e-ink, because pale greys vanish there.

**Covers** are navy, black with a red spine, burgundy or green, each with a darker spine and a white
label. The colour comes from the notebook's id, so it's the same on every device. On e-ink they are
white with a black spine.

## Lettering

Andika (SIL Open Font License), regular and bold: letters made for reading, close to those taught at
school. The files are SIL's own, unmodified, because the name is reserved for unmodified files; the
licence is next to them in `assets/fonts`. Letters it doesn't have (Greek, symbols) come from egui's
fonts. Titles 21, text and buttons 15, notes and section labels 12.5. Use `ui_font`, `ui_bold` and
`.bold()`.

Text typed on pages and on charts keeps egui's own family, `FontId::proportional`: it was laid out
with it and must not move.

## Shapes

- Square corners everywhere, no pills. Round only what is round: a tool's own shape, a handle.
- No shadows. A line one point wide sets a surface apart; what's picked is thicker, filled or sticks
  out, so it shows without colour.
- One set of line icons, drawn for the app. Tools are drawn as objects only in the pen case.

## Behaviour

- What is touched answers in the same frame. No animations of the interface.
- Tools never move when their options change.
- Everything has a visible way in: a gesture or a key is always the second way.
- No sentences on the screens that explain the interface: the tour does that.

## Paper

Lines every centimetre, squares and dots every 5 mm, all in the same pale grey. Ruled pages have a red
margin 2 cm in, on the screen and in PDFs, unless it's switched off. Ready-made layouts and imported
pages have none.

## Words

Sentence case. A button says what it does: "Save as PDF…", not "Export". "…" when something is still
asked. Short messages say what happened, and how to take it back if they can.
