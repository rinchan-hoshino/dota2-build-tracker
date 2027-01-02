# Third-Party Notices

Dota 2 Build Tracker (DBT) is released under the [MIT License](LICENSE). Below is a complete separation of (A) bundled or linked open-source software and models, (B) public community statistics and wiki references, and (C) Valve Corporation game asset and trademark disclaimers.

---

## A. Bundled / Linked Open-Source Software & Models

### 1. Midway of Madness Plus (MIT License)
- **Repository**: `https://github.com/umidsodikov/midway-of-madness-plus`
- **Copyright**: `Copyright (c) 2026 Umid Sodikov`
- **License**: MIT License (full text reproduced below)
- **Reused / Adapted Scope**:
  - Local OCR recognition pipeline and shop/slot geometry adaptation (`src/core/midway/ocr_nn.rs`, `src/core/midway/mom_place.rs`, `src/core/midway/mom_icons.rs`)
  - Core Midway parsing, matching, and helper modules (`src/core/midway/mom/*.rs`)
  - Static game metadata tables and logistic regression win-rate weights (`src/core/midway/mom_data/*.json`, including `win_model.json`, `tables.json`, `economy.json`, `offers.json`, `rewards.json`, `skills.json`, `phrases.json`, `words.json`, `items.json`, `affixes.json`, `souvenirs.json`)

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

### 2. PaddleOCR / RapidOCR Models (Apache License 2.0)
- **Origin**: PaddlePaddle PaddleOCR (`https://github.com/PaddlePaddle/PaddleOCR`) and RapidAI RapidOCR (`https://github.com/RapidAI/RapidOCR`)
- **License**: Apache License, Version 2.0 (full text in [`LICENSE-APACHE`](LICENSE-APACHE))
- **Bundled Files**: `models/PP-OCRv6_det_small.onnx`, `models/PP-OCRv6_rec_small.onnx`, `models/letters.txt` (used for offline local shop and dialog text recognition; see `models/NOTICE.md`).

### 3. rten & rten-tensor (MIT OR Apache-2.0)
- **Repository**: `https://github.com/robertknight/rten`
- **License**: Dual-licensed under MIT OR Apache-2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- **Usage**: Pure-Rust neural network inference runtime powering local offline OCR.

### 4. GPUI & GPUI Component (Apache License 2.0)
- **Origin**: `zed-industries/zed` (`gpui`, `gpui_platform`) and `gpui-component`
- **License**: Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- **Usage**: GPU-accelerated native Rust UI framework powering the DBT desktop overlay.

### 5. OpenCC (Apache License 2.0)
- **Repository**: `https://github.com/BYVoid/OpenCC`
- **License**: Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- **Usage**: Build-time Simplified-to-Traditional Chinese dictionary conversion used by `xtask` when generating `assets/i18n_dota2.json`.

---

## B. Public Community Statistics & Wiki References

The following community resources are referenced for public game statistics or mechanics documentation only. DBT does **not** bundle any source code or copyrighted guide text from these projects:

- **DC Build Brain** (`https://github.com/madonchik123/dc-build-brain`, All Rights Reserved / no open-source license): Public high-difficulty replay statistics (`dc-brain-rows`) referenced offline to compute DBT's independent build archetype aggregations. No source code or copyrighted text from `dc-build-brain` is distributed in DBT.
- **Midway of Madness Wiki** (`https://midwayofmadness.wiki.gg/`): Community wiki referenced for event and affix mechanics. All 25 custom event/item affix icons (`aug_icon_index` 167–191) are original vector SVG artwork drawn in `assets/icons/original_affixes/`.
- **OpenDota Public API** (`https://www.opendota.com/`): Public keyless high-MMR hero statistics and matchup matrices used for Mode 1 draft analytics (`assets/meta_matrix.json`).

---

## C. Unofficial Fan Tool & Valve Corporation Disclaimer

Dota 2 Build Tracker (DBT) is an independent, free, open-source community tool and is **not** affiliated with, endorsed by, or sponsored by Valve Corporation.

Dota 2, the Dota 2 logo, and all in-game hero portraits, item/ability/souvenir icons, and game names are trademarks and/or copyrights of Valve Corporation. DBT interacts with Dota 2 exclusively via Valve's official local Game State Integration (`-gamestateintegration`) and read-only screen capture.
