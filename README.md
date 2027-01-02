# Dota 2 Build Tracker (DBT)

An open-source Windows overlay for Dota 2's **The Midway of Madness** and standard **All Pick / Captains Mode** drafting.

## Overview

- **The Midway of Madness**: Recommends Difficulty 5 item builds, augment choices, and skill order, or lets you switch to a manual watchlist for items and augments you pick yourself. In-game, it highlights shop buys, optimal slots on the 3x3 socket grid, and NPC visitor trades based on your current gold, lives, and inventory.
- **Standard Draft**: Tracks pick/ban phases in All Pick and Captains Mode with hero win rates, matchup counters, and lineup balance.
- **Read-Only**: Uses Valve's local Game State Integration (`-gamestateintegration`) and Windows screen capture with bundled offline OCR. No login, memory reading, DLL injection, or input automation.

## Quick Start

Requires Windows 10/11 (x64) with Dota 2 running in **Borderless Window** or **Windowed** mode.

1. Download the latest `DBT-v*-win64-portable.zip` from [GitHub Releases](https://github.com/rinchan-hoshino/dota2-build-tracker/releases) and extract it anywhere.
2. Add `-gamestateintegration` to **Dota 2 -> Properties -> General -> Launch Options** in Steam.
3. Run `dbt.exe` (it writes `gamestate_integration_dbt.cfg` to your Dota 2 folder automatically).
4. Launch Dota 2. Press `Alt+B` anytime to show or hide the overlay.

## Credits & License

Thanks to the community projects and open data behind DBT:

- [Midway of Madness Plus](https://github.com/umidsodikov/midway-of-madness-plus) by Umid Sodikov (MIT License)
- [DC Build Brain](https://github.com/madonchik123/dc-build-brain) by madonchik123
- [Midway of Madness Wiki](https://midwayofmadness.wiki.gg/)
- [OpenDota](https://www.opendota.com/)

Released under the [MIT License](LICENSE). Dota 2 and related assets are trademarks and copyrights of Valve Corporation.
