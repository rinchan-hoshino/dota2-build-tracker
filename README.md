# Dota 2 Build Tracker (DBT)

An open-source Windows overlay for Dota 2's **The Midway of Madness** and standard **All Pick / Captains Mode** drafting.

## Overview

- **The Midway of Madness**: Recommends Difficulty 5/6 item builds, augment choices, and skill order, or lets you switch to a manual watchlist for items and augments you pick yourself. In-game, it highlights shop buys, optimal slots on the 3x3 socket grid, and NPC visitor trades based on your current gold, lives, and inventory.
- **Standard Draft**: Tracks pick/ban phases in All Pick and Captains Mode with hero win rates, matchup counters, and lineup balance.
- **Read-Only**: Uses Valve's local Game State Integration (`-gamestateintegration`) and Windows screen capture with bundled offline OCR. No login, memory reading, DLL injection, or input automation.

## Quick Start

Requires Windows 10/11 (x64) with Dota 2 running in **Borderless Window** or **Windowed** mode.

1. Download the latest `DBT-v*-win64-portable.zip` from [GitHub Releases](https://github.com/rinchan-hoshino/dota2-build-tracker/releases) and extract it anywhere.
2. Add `-gamestateintegration` to **Dota 2 -> Properties -> General -> Launch Options** in Steam.
3. Run `dbt.exe` (it writes `gamestate_integration_dbt.cfg` to your Dota 2 folder automatically).
4. Launch Dota 2. Press `Alt+B` anytime to show or hide the overlay.

## Open-Source Software & Community References

### Bundled / Linked Open-Source Software & Models
- [Midway of Madness Plus](https://github.com/umidsodikov/midway-of-madness-plus) — Copyright (c) 2026 Umid Sodikov (MIT License)
- [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) / [RapidOCR](https://github.com/RapidAI/RapidOCR) PP-OCRv6 models (Apache License 2.0)
- [GPUI](https://github.com/zed-industries/zed) & [rten](https://github.com/robertknight/rten) (Apache License 2.0 / MIT)

### Public Community Statistics & Wiki References
- [DC Build Brain](https://github.com/madonchik123/dc-build-brain) — public high-difficulty replay statistics reference (no code bundled)
- [Midway of Madness Wiki](https://midwayofmadness.wiki.gg/) — community mechanics reference
- [OpenDota](https://www.opendota.com/) — public hero matchup statistics

## License & Disclaimer

Released under the [MIT License](LICENSE). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [LICENSE-APACHE](LICENSE-APACHE) for complete third-party license texts.

Dota 2 Build Tracker (DBT) is an independent, free, open-source community tool and is not affiliated with, endorsed by, or sponsored by Valve Corporation. Dota 2 and all in-game hero, ability, and item names and icons are the property of Valve Corporation.
