# Fonts

Both fonts come from Halyard's design package
(`kitefold-labs/halyard/design/halyard-web/css/fonts/`), where they ship as
WOFF2. egui reads only TTF/OTF, so each was decompressed to TTF. That is
format conversion only: no glyph, metric or name table was changed.

| File | Font | Copyright (from the font's own `name` table) | Licence |
|---|---|---|---|
| `SpaceGrotesk-Variable.ttf` | Space Grotesk, variable `wght` | Copyright 2020 The Space Grotesk Project Authors (https://github.com/floriankarsten/space-grotesk) | SIL OFL 1.1 |
| `JetBrainsMono-Variable.ttf` | JetBrains Mono, variable `wght` | Copyright 2020 The JetBrains Mono Project Authors (https://github.com/JetBrains/JetBrainsMono) | SIL OFL 1.1 |

`OFL.txt` is the licence text, carrying both copyright notices.

Halyard's package names three weight files per family, but they are one
identical variable font, so the console sets 400, 500 and 600 on the `wght`
axis (`src/theme.rs`) rather than shipping three files.
