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
use dbt::core::midway::recommend::{
    build_midway_section_vms, MidwayViewTransientState, OtherCategory,
};
use dbt::core::midway::MidwaySession;
use dbt::core::model::{AppMode, DraftAction, DraftMode, DraftState, HeroDb, OpacityPreset, SyncSource};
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
    MidwayMainCollapsed,
    MidwayOtherPoolExpanded,
    MidwaySouvenirDrawerExpanded,
    MidwayEnLocale,
    RankedBpParity,
}

impl PreviewScenario {
    fn from_arg(s: &str) -> Self {
        match s {
            "midway-main" => Self::MidwayMainCollapsed,
            "midway-other-pool" => Self::MidwayOtherPoolExpanded,
            "midway-souvenir-drawer" => Self::MidwaySouvenirDrawerExpanded,
            "midway-en" => Self::MidwayEnLocale,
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
        let mut midway_db_val = load_midway_db();
        let assets = Arc::new(GpuiAssetCache::load_embedded());

        let (lang, mode) = match scenario {
            PreviewScenario::MidwayEnLocale => (Language::EnUs, AppMode::Midway),
            PreviewScenario::RankedBpParity => (Language::ZhCn, AppMode::DraftBp),
            _ => (Language::ZhCn, AppMode::Midway),
        };

        // In the souvenir drawer verification scenario, include a non-augmentable souvenir
        // (`monkeys_paw`) in Invoker's active archetype preview stats so the single viewport
        // simultaneously exercises Upgrade badge, Base Only badge, expanded exclusive augments
        // drawer, and plain non-augmentable souvenir row (no badge, no fold chevron).
        if matches!(scenario, PreviewScenario::MidwaySouvenirDrawerExpanded) {
            if let Some(hero) = midway_db_val
                .raw
                .heroes
                .iter_mut()
                .find(|h| h.npc == "npc_dota_hero_invoker")
            {
                if let Some(arch) = hero.build_archetypes.first_mut() {
                    arch.souv_stats.retain(|k, _| {
                        matches!(
                            k.as_str(),
                            "gorgons_gem" | "side_gunner" | "arcane_bolt" | "lightning_hands"
                        )
                    });
                    arch.souv_stats.insert("monkeys_paw".to_string(), 14.2);
                }
            }
        }
        let midway_db = Arc::new(midway_db_val);

        let mut session = MidwaySession::new(&midway_db, BTreeMap::new(), false);
        session.select_hero(&midway_db, "npc_dota_hero_invoker");

        let vms = build_midway_section_vms(&midway_db, &session, &session.board, lang);
        if matches!(scenario, PreviewScenario::MidwaySouvenirDrawerExpanded) {
            for (i, sv) in vms.souvenirs.iter().take(6).enumerate() {
                println!(
                    "[souv-top6] #{i} short={} name={} has_aug={} rec_upg={} augs={}",
                    sv.souvenir_short,
                    sv.display_name,
                    sv.has_augments,
                    sv.recommend_upgrade,
                    sv.exclusive_augments.len()
                );
            }
        }
        let featured_souv = vms
            .souvenirs
            .iter()
            .take(6)
            .find(|s| s.has_augments && s.exclusive_augments.len() >= 2)
            .or_else(|| vms.souvenirs.iter().take(6).find(|s| s.has_augments))
            .map(|s| s.souvenir_short.clone());

        let mut transient = MidwayViewTransientState::default();
        match scenario {
            PreviewScenario::MidwayMainCollapsed => {
                transient.kits_open = true;
                transient.augments_open = false;
                transient.skill_route_open = false;
                transient.souvenirs_open = false;
                transient.other_pool_open = false;
                transient.expanded_souvenir_short = None;
            }
            PreviewScenario::MidwayOtherPoolExpanded => {
                session.other_category = OtherCategory::Physical;
                transient.kits_open = true;
                transient.other_pool_open = true;
                transient.augments_open = false;
                transient.skill_route_open = false;
                transient.souvenirs_open = false;
            }
            PreviewScenario::MidwaySouvenirDrawerExpanded => {
                transient.kits_open = false;
                transient.augments_open = false;
                transient.skill_route_open = false;
                transient.souvenirs_open = true;
                transient.expanded_souvenir_short = featured_souv;
            }
            PreviewScenario::MidwayEnLocale => {
                transient.kits_open = true;
                transient.augments_open = false;
                transient.skill_route_open = false;
                transient.souvenirs_open = true;
                transient.expanded_souvenir_short = featured_souv;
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
