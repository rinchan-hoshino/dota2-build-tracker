# Third-Party Notices

Fulcrum is released under the MIT License and incorporates or derives offline game metadata from the following public read-only sources:

## 1. Midway of Madness Plus (`umidsodikov/midway-of-madness-plus`)
- **Usage**: Offline high-difficulty winrate statistics, item build statistics, and Dark Carnival Act II item/souvenir/affix localization tables used by `xtask fetch-rpg-data` to bake `assets/rpg_catalog.json`; additionally inspired Windows `zh-Hans-CN` + `en-US` dual-engine offline OCR handling, CJK split-radical OCR repair patterns, and `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` overlay self-occlusion avoidance.
- **License**: MIT License
- **Copyright**: Copyright (c) 2026 Umid Sodikov

```text
MIT License

Copyright (c) 2026 Umid Sodikov

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## 2. Midway of Madness Guide (`highestop/dota2-midway-of-madness`)
- **Usage**: Offline Dark Carnival Act II antique/mode-item/souvenir icons (`site/assets/icons/*.webp`, `site/assets/sim-items/*.webp`, `site/assets/components/*.webp`, `site/assets/augments/*.webp`) and custom/new-hero ability icons (`site/assets/abilities/*.webp`) transcoded by `xtask build-rpg-icons` into `assets/rpg_icons.bin`.
- **License**: MIT License
- **Copyright**: Copyright (c) 2026 highestop

```text
MIT License

Copyright (c) 2026 highestop

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Dota 2 game assets, icons, hero artwork, and trademarks remain the property of Valve Corporation.

## 3. Dota 2 Game Data (`SteamDatabase/GameTracking-Dota2`)
- **Usage**: Public read-only mirror of Valve Dota 2 Dark Carnival Act II hero list and game mode definitions. Dota 2 and its game assets are trademarks and property of Valve Corporation.

## 4. OpenDota Public API (`api.opendota.com`)
- **Usage**: Public keyless high-MMR hero statistics and matchup tables used by Mode 1 (`xtask fetch-meta` and incremental WinHTTP refresh).
