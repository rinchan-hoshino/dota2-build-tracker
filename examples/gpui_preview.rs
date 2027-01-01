//! Local macOS GPUI 0.3.0 native renderer harness for @2x visual verification of DBT Window 2.
//!
//! Renders the exact production GPUI views (`panorama_armor_shell`, `render_top_bar`,
//! `render_midway_body`, `render_draft_body`, `render_footer_status`) at 460x600 DIP (@2x = 920x1200)
//! in a real borderless macOS GPUI Metal window, captures the window via `screencapture -l <wid>`,
//! and exits cleanly.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, px, size, App, AppContext, Bounds, Context, Entity, IntoElement, ParentElement, Render,
    ScrollHandle, Styled, Window, WindowBounds, WindowDecorations, WindowKind, WindowOptions,
};
use gpui_component::input::InputState;
use gpui_component::Root;

use dbt::core::engine::recommend_i18n;
use dbt::core::i18n::{tr, Language, UiKey};
use dbt::core::midway::data::MidwayDb;
use dbt::core::midway::models_sync::ModelSyncStatus;
use dbt::core::midway::recommend::{MidwayViewTransientState, OtherCategory};
use dbt::core::midway::MidwaySession;
use dbt::core::model::{
    AppMode, DraftAction, DraftMode, DraftState, HeroDb, MidwaySectionMode, OpacityPreset,
    SyncSource,
};
use dbt::core::updater::UpdateState;
use dbt::platform::gpui_assets::GpuiAssetCache;
use dbt::platform::gpui_bevel::panorama_armor_shell;
use dbt::platform::gpui_chrome::{render_footer_status, render_top_bar, TopBarProps};
use dbt::platform::gpui_draft::{render_draft_body, DraftViewProps};
use dbt::platform::gpui_midway::{render_midway_body, MidwayViewProps};
use dbt::platform::gpui_theme::{PanoramaSkin, PanoramaTheme, WINDOW_H_DIP, WINDOW_W_DIP};
use dbt::platform::{load_hero_db, load_midway_db};

#[derive(Clone, Copy, Debug)]
enum PreviewScenario {
    V070AllKitDefault,
    V070CustomModeActive,
    V070AugSkillCustom,
    V070SkillAndKitExpanded,
    V070EnCustomLocale,
    RankedBpParity,
}

impl PreviewScenario {
    fn from_arg(s: &str) -> Self {
        match s {
            "v070-all-kit" | "midway-main" => Self::V070AllKitDefault,
            "v070-custom-mode" | "midway-other-pool" => Self::V070CustomModeActive,
            "v070-aug-skill-custom" => Self::V070AugSkillCustom,
            "v070-skill-kit" | "midway-skill-souvenirs" => Self::V070SkillAndKitExpanded,
            "v070-en" | "midway-en" => Self::V070EnCustomLocale,
            "ranked-bp" => Self::RankedBpParity,
            other => {
                eprintln!("Unknown scenario: {other}");
                std::process::exit(2);
            }
        }
    }
}

struct PreviewView {
    lang: Language,
    mode: AppMode,
    hero_db: Arc<HeroDb>,
    midway_db: Arc<MidwayDb>,
    session: MidwaySession,
    transient: MidwayViewTransientState,
    scroll: ScrollHandle,
    assets: Arc<GpuiAssetCache>,
    draft: DraftState,
    report: dbt::core::engine::DraftReport,
    comfort: HashSet<u16>,
    hero_search_input: Entity<InputState>,
    draft_search_input: Entity<InputState>,
}

impl PreviewView {
    fn new(scenario: PreviewScenario, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hero_db = Arc::new(load_hero_db());
        let midway_db = Arc::new(load_midway_db());
        let assets = Arc::new(GpuiAssetCache::load_embedded());

        let (lang, mode) = match scenario {
            PreviewScenario::V070EnCustomLocale => (Language::EnUs, AppMode::Midway),
            PreviewScenario::RankedBpParity => (Language::ZhCn, AppMode::DraftBp),
            _ => (Language::ZhCn, AppMode::Midway),
        };

        let mut session = MidwaySession::new(&midway_db, BTreeMap::new(), false);
        session.select_hero(&midway_db, "npc_dota_hero_snapfire");

        let mut transient = MidwayViewTransientState::default();
        match scenario {
            PreviewScenario::V070AllKitDefault => {
                // Default v0.7.0 state: all 3 sections in Kit mode, Souvenirs section completely gone.
                transient.kits_open = true;
                transient.augments_open = true;
                transient.skill_route_open = false;
            }
            PreviewScenario::V070CustomModeActive => {
                // Custom mode showcase: Equipment Custom (2 pinned items) + Augments Custom (2 pinned augs)
                // + Skill Route Custom (reordered Q/W/E/R).
                session.set_items_mode(&midway_db, MidwaySectionMode::Custom);
                session.toggle_star(&midway_db, "item_greater_crit");
                session.toggle_star(&midway_db, "item_satanic");
                session.set_augments_mode(&midway_db, MidwaySectionMode::Custom);
                let sample_augs: Vec<String> = midway_db
                    .raw
                    .affixes
                    .iter()
                    .filter(|a| a.hero == "npc_dota_hero_snapfire" && a.pool == "Ability")
                    .take(2)
                    .map(|a| a.short.clone())
                    .collect();
                for a in sample_augs {
                    session.toggle_augment_star(&midway_db, &a);
                }
                session.set_skill_mode(&midway_db, MidwaySectionMode::Custom);
                session.move_skill_prio(&midway_db, "E", -1);
                session.other_category = OtherCategory::Physical;
                transient.kits_open = true;
                transient.augments_open = true;
                transient.skill_route_open = true;
            }
            PreviewScenario::V070AugSkillCustom => {
                // Custom mode showcase (lower sections visible): Equipment collapsed with ★ 2,
                // Augments Custom expanded (2 starred augments) + Skill Route Custom expanded with ▲/▼ & ↺.
                session.set_items_mode(&midway_db, MidwaySectionMode::Custom);
                session.toggle_star(&midway_db, "item_greater_crit");
                session.toggle_star(&midway_db, "item_satanic");
                session.set_augments_mode(&midway_db, MidwaySectionMode::Custom);
                let sample_augs: Vec<String> = midway_db
                    .raw
                    .affixes
                    .iter()
                    .filter(|a| a.hero == "npc_dota_hero_snapfire" && a.pool == "Ability")
                    .take(2)
                    .map(|a| a.short.clone())
                    .collect();
                for a in sample_augs {
                    session.toggle_augment_star(&midway_db, &a);
                }
                session.set_skill_mode(&midway_db, MidwaySectionMode::Custom);
                session.move_skill_prio(&midway_db, "E", -1);
                transient.kits_open = false;
                transient.augments_open = true;
                transient.skill_route_open = true;
            }
            PreviewScenario::V070SkillAndKitExpanded => {
                // Kit mode with Skill Route expanded (showing baked 1-10 icon sequence) + expanded kit #1
                transient.kits_open = false;
                transient.augments_open = true;
                transient.skill_route_open = true;
            }
            PreviewScenario::V070EnCustomLocale => {
                session.set_skill_mode(&midway_db, MidwaySectionMode::Custom);
                transient.kits_open = true;
                transient.augments_open = false;
                transient.skill_route_open = true;
            }
            PreviewScenario::RankedBpParity => {}
        }

        // Populate a realistic Ranked All Pick draft for Mode 1 parity check.
        let mut draft = DraftState::default();
        draft.mode = DraftMode::AllPick;
        draft.sync_source = SyncSource::GsiPlayer;
        draft.radiant_picks[0] = hero_db.hero_id_by_npc("npc_dota_hero_juggernaut");
        draft.radiant_picks[1] = hero_db.hero_id_by_npc("npc_dota_hero_invoker");
        draft.radiant_picks[2] = hero_db.hero_id_by_npc("npc_dota_hero_tidehunter");
        draft.dire_picks[0] = hero_db.hero_id_by_npc("npc_dota_hero_phantom_assassin");
        draft.dire_picks[1] = hero_db.hero_id_by_npc("npc_dota_hero_queenofpain");
        draft.dire_picks[2] = hero_db.hero_id_by_npc("npc_dota_hero_axe");
        draft.radiant_bans[0] = hero_db.hero_id_by_npc("npc_dota_hero_pudge");
        draft.dire_bans[0] = hero_db.hero_id_by_npc("npc_dota_hero_tinker");

        let comfort = HashSet::new();
        let report = recommend_i18n(&hero_db, &draft, &comfort, 5, lang);

        let hero_search_input = cx.new(|cx| InputState::new(window, cx));
        let draft_search_input = cx.new(|cx| InputState::new(window, cx));

        Self {
            lang,
            mode,
            hero_db,
            midway_db,
            session,
            transient,
            scroll: ScrollHandle::new(),
            assets,
            draft,
            report,
            comfort,
            hero_search_input,
            draft_search_input,
        }
    }
}

impl Render for PreviewView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let skin = match self.mode {
            AppMode::Midway => PanoramaSkin::MidwayTheater,
            AppMode::DraftBp => PanoramaSkin::DraftSlate,
        };
        let theme = PanoramaTheme::resolve_skin(skin, OpacityPreset::Standard, false);
        let update_state = UpdateState::Idle;

        let top_bar = render_top_bar(
            &TopBarProps {
                lang: self.lang,
                mode: self.mode,
                opacity: OpacityPreset::Standard,
                click_through: false,
                ct_hovered: false,
                ct_pressed: false,
                on_ct_bounds: None,
                pinned_topmost: true,
                settings_open: false,
                model_sync_status: ModelSyncStatus::Ready,
                update_state: &update_state,
                assets: &self.assets,
            },
            &theme,
            |_, _, _| {},
        );

        let body = if self.mode == AppMode::Midway {
            render_midway_body(
                &MidwayViewProps {
                    lang: self.lang,
                    hero_db: &self.hero_db,
                    midway_db: &self.midway_db,
                    session: &self.session,
                    assets: &self.assets,
                    transient: &self.transient,
                    scroll_handle: &self.scroll,
                    hero_search_input: &self.hero_search_input,
                },
                &theme,
                |_, _, _| {},
            )
        } else {
            render_draft_body(
                &DraftViewProps {
                    lang: self.lang,
                    db: &self.hero_db,
                    draft: &self.draft,
                    report: &self.report,
                    comfort_heroes: &self.comfort,
                    assets: &self.assets,
                    gsi_connected: true,
                    gsi_opt_present: true,
                    gsi_opt_copied: false,
                    active_slot: None,
                    search_active: false,
                    search_hits: &[],
                    selected_hit_idx: 0,
                    rec_tab: DraftAction::Pick,
                    draft_search_input: &self.draft_search_input,
                },
                &theme,
                |_, _, _| {},
            )
        };

        let status_left = tr(self.lang, UiKey::StatusGsiLive).to_string();
        let footer = render_footer_status(true, &status_left, None, &theme);

        let inner = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(top_bar)
            .child(body)
            .child(footer);

        panorama_armor_shell(&theme, inner.into_any_element())
    }
}

fn find_own_window_id(pid: u32) -> Option<u32> {
    let script = format!(
        r#"import CoreGraphics
let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
for w in list {{
    if let p = w[kCGWindowOwnerPID as String] as? Int, p == {pid},
       let b = w[kCGWindowBounds as String] as? [String: Any],
       let width = b["Width"] as? Double, let height = b["Height"] as? Double,
       abs(width - 460.0) <= 30.0 && abs(height - 600.0) <= 60.0,
       let num = w[kCGWindowNumber as String] as? Int {{
        print(num)
        break
    }}
}}
"#
    );
    let out = Command::new("/usr/bin/swift")
        .args(["-e", &script])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    s.trim().parse::<u32>().ok()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: gpui_preview <scenario> <output_png_path>");
        std::process::exit(2);
    }
    let scenario = PreviewScenario::from_arg(&args[1]);
    let out_path = PathBuf::from(&args[2]);
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        let bounds = Bounds::centered(None, size(px(WINDOW_W_DIP), px(WINDOW_H_DIP)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_decorations: Some(WindowDecorations::Client),
            titlebar: None,
            kind: WindowKind::Normal,
            is_resizable: false,
            is_minimizable: false,
            focus: true,
            show: true,
            ..Default::default()
        };

        let pid = std::process::id();
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            let _win = cx
                .open_window(opts, move |window, cx| {
                    let view = cx.new(|cx| PreviewView::new(scenario, window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                })
                .await;
            let _win = match _win {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("open_window failed: {e:?}");
                    let _ = cx.update(|cx| cx.quit());
                    return;
                }
            };
            let _ = cx.update(|cx| cx.activate(true));

            // Wait for GPUI Metal frames and 150ms drawer AnimationExt to settle cleanly.
            cx.background_executor()
                .timer(Duration::from_millis(900))
                .await;

            if let Some(wid) = find_own_window_id(pid) {
                let status = Command::new("/usr/sbin/screencapture")
                    .args(["-l", &wid.to_string(), "-o", "-x"])
                    .arg(&out_path)
                    .status();
                match status {
                    Ok(st) if st.success() => {
                        println!("Captured {} (wid={wid})", out_path.display());
                    }
                    Ok(st) => {
                        eprintln!("screencapture failed with status {st}");
                    }
                    Err(e) => {
                        eprintln!("screencapture spawn error: {e}");
                    }
                }
            } else {
                eprintln!("Could not locate GPUI window ID for pid={pid}");
            }

            let _ = _win;
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
