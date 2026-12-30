# Third-Party Notices

Dota 2 Build Tracker (DBT) is released under the MIT License and incorporates or builds upon the following open-source libraries, models, and public read-only game data sources:

## 1. OpenDota Public API (`api.opendota.com`)
- **Usage**: Public keyless high-MMR hero statistics and matchup matrices used by `xtask fetch-meta` and incremental WinHTTP refresh (`assets/meta_matrix.json`).

## 2. Valve / Steam Dota 2 Game Assets & GSI
- **Usage**: Official 16:9 hero portrait artwork fetched by `xtask build-portraits` into the offline `assets/hero_portraits.bin` atlas, and official local Game State Integration (GSI) JSON protocol. Dota 2 and its game assets, icons, hero artwork, and trademarks remain the property of Valve Corporation.

## 3. rten (`rten`, `rten-tensor`)
- **License**: MIT / Apache-2.0
- **Usage**: Pure-Rust neural network inference runtime powering local offline OCR in Mode 2 (Midway of Madness).

## 4. PaddleOCR / PP-OCRv6 Models
- **License**: Apache-2.0 (PaddleOCR)
- **Usage**: Offline Chinese/English text detection and recognition ONNX models (`PP-OCRv6_det_small.onnx`, `PP-OCRv6_rec_small.onnx`, `letters.txt`) bundled in `models/` for local shop and dialog text recognition.

## 5. Midway of Madness Community Projects & Data
- **Projects**: [`midway-of-madness-cn`](https://github.com/umidsodikov/midway-of-madness-plus) / Midway of Madness community wiki (`midway-of-madness-wiki.pages.dev`) and community replay analytics (`madonchik123/dc-build-brain`).
- **Usage**: Item, affix, souvenir metadata, shop geometry conventions, and aggregated statistical baselines for Mode 2 (Midway of Madness).

## 6. GPUI & GPUI Component (`gpui`, `gpui_platform`, `gpui-component`)
- **License**: Apache-2.0
- **Usage**: GPU-accelerated native Rust UI framework powering Window 2 (DBT Forged Bronze Theater / Obsidian Iron side panel, native IME search inputs, and inline SVG chrome).
