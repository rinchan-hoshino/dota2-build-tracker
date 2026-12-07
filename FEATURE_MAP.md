# DotaBP Feature Map

## Portable Core (`src/core/`)
- `model.rs`: `MetaMatrix`, `HeroData`, `HeroDb` (indexed by hero ID / NPC name / symmetric matchup lookup), `DraftState` (5v5 slots, bans, role filter, comfort filter), `UserPrefs` (local comfort stars & window placement).
- `engine.rs`: Unified 3D log-odds recommendation engine (`logit(p) = ln(p/(1-p))`):
  - Empirical Bayes shrinkage (`κ = 150`) orthogonal counter residual `S_cnt(h, e)` stripping base winrates to prevent double counting.
  - Complementary tactical synergy residual `S_syn(h, a)` with role-overlap penalty.
  - 6-dimensional concave saturation composition potential `ΔΦ_comp = Σ λ_k ln(1 + C_k / τ_k)` (先手硬控、前排承伤、推进折塔、团战爆发、物理持续/肉山、线优抗压).
  - Top-6 hero picks with expected winrate `σ(z)`, net gain `ΔP%`, top-3 explanation badges, and enemy high-threat pick/ban warnings.
- `search.rs`: Instant hero search supporting Chinese names, English names, pinyin initials & community slang (`df/am/敌法`, `sf/ym/影魔`, `kael/卡尔`, etc.).
- `gsi.rs`: Dota 2 GSI JSON payload parser, phase state machine (`HeroSelection` / `StrategyTime` / `InGame`), `gamestate_integration_dotabp.cfg` generator (`127.0.0.1:43895`), Steam `libraryfolders.vdf` parser, and read-only `-gamestateintegration` detector.
- `vision.rs`: 16:9 (1080p / 2K / 4K) top-bar 10-slot coordinate mapper, color + luminance-gradient NCC portrait matcher, and read-only Valve VPK v1/v2 directory inspector.
- `hotkey.rs`: Cross-platform Win32 virtual-key hotkey specification parser & formatter (`Alt+B` default).

## Windows Native Platform (`src/platform/`)
- `d2d.rs`: Hardware D3D11 (WARP fallback) + DXGI + DirectComposition + Direct2D + DirectWrite graphics engine & per-monitor DPI-aware `DCompTarget`.
- `ui.rs`: Flat dark esports tactical board (`420×528` DIP expanded + `188×36` DIP collapsed mini pill) with Radiant/Dire 5v5 slots, quick search dropdown, role tabs, `★ 顺手池` toggle, Top-6 recommendations, threat warning bar, and GSI/vision status footer.
- `app.rs`: Win32 message loop, global `Alt+B` hotkey, drag/pin/collapse/hide, IMM32 Chinese IME composition positioning, and `--demo-capture` live verification mode.
- `steam.rs`: `HKCU\Software\Valve\Steam` + `libraryfolders.vdf` Dota 2 auto-discovery, automatic `gamestate_integration_dotabp.cfg` installation (never mutates `localconfig.vdf`), and local `pak01_dir.vpk` verification.
- `gsi_server.rs`: Zero-dependency `127.0.0.1:43895` HTTP POST listener thread.
- `capture.rs`: 100% passive GDI `BitBlt` top-bar scanner (zero game memory reads, zero DLL injection) and DWM window BMP capture helper.
- `winhttp.rs`: Keyless WinHTTP background incremental updater for OpenDota `/api/heroStats` into `%LOCALAPPDATA%\DotaBP\meta_matrix.json`.
- `tray.rs` & `single_instance.rs`: System tray icon/menu and single-instance mutex activation.

## Data & Asset Pipeline (`tools/`)
- `fetch_opendota_matrix.py`: Rate-limited (`<=55 req/min`) OpenDota `heroStats` + per-hero `matchups` fetcher producing compact embedded `assets/meta_matrix.json`.
- `build_icon.py`: Deterministic rasterizer from Bauhaus geometric `assets/icon.svg` to `assets/icon.png` and multi-resolution `assets/dotabp.ico`.
