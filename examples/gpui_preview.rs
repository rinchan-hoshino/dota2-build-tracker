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
use dbt::core::updater::{ReleaseManifest, UpdateState, UPDATE_BASE_URL};
use dbt::platform::gpui_assets::GpuiAssetCache;
use dbt::platform::gpui_bevel::panorama_armor_shell;
use dbt::platform::gpui_chrome::{
    render_about_modal, render_footer_status, render_top_bar, TopBarProps,
};
use dbt::platform::gpui_draft::{render_draft_body, DraftViewProps};
use dbt::platform::gpui_midway::{render_midway_body, MidwayViewProps};
use dbt::platform::gpui_theme::{PanoramaSkin, PanoramaTheme, WINDOW_H_DIP, WINDOW_W_DIP};
use dbt::platform::{load_hero_db, load_midway_db};

#[derive(Clone, Copy, Debug)]
enum PreviewScenario {
    V070AllKitDefault,
    V070KitsAndAugsExpanded,
    V070CustomModeActive,
    V070CustomAugsExpanded,
    V070CustomSkillFull,
    V070SkillKit1To10,
    V070KitAugsExpanded,
    V070EnCustomLocale,
    V070UpdateAvailableZh,
    V070UpdateAvailableEn,
    V071AboutUpdateZh,
    V071AboutUpdateEn,
    V071LegionAugments,
    V071HoodwinkCustomUtility,
    V071HoodwinkCustomPhysical,
    V071HoodwinkCustomMagic,
    V071HoodwinkCustomFrontline,
    HdrHoodwinkCollapsed,
    HdrHoodwinkOpen3,
    HdrLegionKitCollapsed,
    HdrLegionCustomStarred,
    HdrPtCollapsed,
    RankedBpParity,
    V079EnFocusFlexEndgame,
    V079ZhFocusFlexEndgame,
    V079EnPerkTree48,
    V079ZhPerkTree48,
    V0710ZhAuraSwap,
    V0710EnAuraSwap,
}

impl PreviewScenario {
    fn from_arg(s: &str) -> Self {
        match s {
            "v070-all-kit" | "midway-main" => Self::V070AllKitDefault,
            "v070-kits-augs-expanded" => Self::V070KitsAndAugsExpanded,
            "v070-custom-mode" | "midway-other-pool" => Self::V070CustomModeActive,
            "v070-custom-augs" => Self::V070CustomAugsExpanded,
            "v070-custom-skill-full" | "v070-aug-skill-custom" => Self::V070CustomSkillFull,
            "v070-skill-kit" | "midway-skill-souvenirs" => Self::V070SkillKit1To10,
            "v070-kit-augs-expanded" => Self::V070KitAugsExpanded,
            "v070-en" | "midway-en" => Self::V070EnCustomLocale,
            "v070-update-zh" => Self::V070UpdateAvailableZh,
            "v070-update-en" => Self::V070UpdateAvailableEn,
            "v071-about-update-zh" => Self::V071AboutUpdateZh,
            "v071-about-update-en" => Self::V071AboutUpdateEn,
            "v071-legion-augments" => Self::V071LegionAugments,
            "v071-hoodwink-custom-utility" => Self::V071HoodwinkCustomUtility,
            "v071-hoodwink-custom-physical" => Self::V071HoodwinkCustomPhysical,
            "v071-hoodwink-custom-magic" => Self::V071HoodwinkCustomMagic,
            "v071-hoodwink-custom-frontline" => Self::V071HoodwinkCustomFrontline,
            "hdr-hoodwink-collapsed" => Self::HdrHoodwinkCollapsed,
            "hdr-hoodwink-open3" => Self::HdrHoodwinkOpen3,
            "hdr-legion-kit-collapsed" => Self::HdrLegionKitCollapsed,
            "hdr-legion-custom-starred" => Self::HdrLegionCustomStarred,
            "hdr-pt-collapsed" => Self::HdrPtCollapsed,
            "ranked-bp" => Self::RankedBpParity,
            "v079-en-focus-flex-endgame" => Self::V079EnFocusFlexEndgame,
            "v079-zh-focus-flex-endgame" => Self::V079ZhFocusFlexEndgame,
            "v079-en-perk-tree-48" => Self::V079EnPerkTree48,
            "v079-zh-perk-tree-48" => Self::V079ZhPerkTree48,
            "v0710-zh-aura-swap" => Self::V0710ZhAuraSwap,
            "v0710-en-aura-swap" => Self::V0710EnAuraSwap,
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
    update_state: UpdateState,
    show_about_modal: bool,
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
            PreviewScenario::V070EnCustomLocale
            | PreviewScenario::V070UpdateAvailableEn
            | PreviewScenario::V071AboutUpdateEn
            | PreviewScenario::V079EnFocusFlexEndgame
            | PreviewScenario::V079EnPerkTree48
            | PreviewScenario::V0710EnAuraSwap => (Language::EnUs, AppMode::Midway),
            PreviewScenario::HdrPtCollapsed => (Language::PtBr, AppMode::Midway),
            PreviewScenario::RankedBpParity => (Language::ZhCn, AppMode::DraftBp),
            _ => (Language::ZhCn, AppMode::Midway),
        };
        let show_about_modal = matches!(
            scenario,
            PreviewScenario::V071AboutUpdateZh | PreviewScenario::V071AboutUpdateEn
        );
        let update_state = match scenario {
            PreviewScenario::V070UpdateAvailableZh
            | PreviewScenario::V070UpdateAvailableEn
            | PreviewScenario::V071AboutUpdateZh
            | PreviewScenario::V071AboutUpdateEn => UpdateState::Available(ReleaseManifest {
                version: "0.7.2".into(),
                published_at: "2027-01-02T01:00:00Z".into(),
                exe_url: format!("{UPDATE_BASE_URL}v0.7.2/dbt.exe"),
                exe_sha256: "a".repeat(64),
                exe_size: 37_200_000,
                zip_url: format!("{UPDATE_BASE_URL}v0.7.2/dbt-v0.7.2-win64.zip"),
                zip_sha256: "b".repeat(64),
                notes: "v0.7.2 preview release notes".into(),
                signature: "c".repeat(128),
            }),
            _ => UpdateState::Idle,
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
            PreviewScenario::V070KitsAndAugsExpanded => {
                // Expanded Kit mode: switch active kit to #2, expand more builds + expand all recommended augments!
                session.select_kit(&midway_db, 1);
                transient.kits_open = true;
                transient.show_all_kits = true;
                transient.augments_open = true;
                transient.show_all_augments = true;
                transient.skill_route_open = false;
            }
            PreviewScenario::V070CustomModeActive => {
                // Custom Equipment showcase: 2 pinned items (`代达罗斯之殇` owned + `撒旦之邪力`) + top selected bar + `导入套装`/`清空`.
                session.bag = vec!["item_greater_crit".into()];
                session.set_items_mode(&midway_db, MidwaySectionMode::Custom);
                session.toggle_star(&midway_db, "item_greater_crit");
                session.toggle_star(&midway_db, "item_satanic");
                session.other_category = OtherCategory::Physical;
                transient.kits_open = true;
                transient.augments_open = false;
                transient.skill_route_open = false;
            }
            PreviewScenario::V070CustomAugsExpanded => {
                // Custom Augments showcase: Equipment collapsed (`★ 2`), Augments in Custom mode
                // expanded showing 2 starred gold rows + full optional pool (`展开全部可选强化 (+18)`).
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
                transient.kits_open = false;
                transient.augments_open = true;
                transient.skill_route_open = false;
            }
            PreviewScenario::V070CustomSkillFull => {
                // Full unclipped Custom Augments + Custom Skill Route showcase:
                // Equipment collapsed (`代达罗斯之殇 · 撒旦之邪力 ★ 2`), Augments Custom expanded (3 rows + expand),
                // and Skill Route Custom showing ALL 4 skill rows (1st..4th) completely inside the viewport!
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
                transient.augments_open = false;
                transient.skill_route_open = true;
            }
            PreviewScenario::V070SkillKit1To10 => {
                // Kit mode Skill Route (Levels 1-10) completely unclipped in viewport!
                transient.kits_open = false;
                transient.augments_open = false;
                transient.skill_route_open = true;
            }
            PreviewScenario::V070KitAugsExpanded => {
                // Kit mode Augments expanded (including owned Voodoo Staff souvenir prefix `巫毒法杖·每次攻击伤害`)!
                session.souvenirs = vec!["item_dark_carnival_relic_death_ward".into()];
                session.recompute(&midway_db, 0);
                transient.kits_open = false;
                transient.augments_open = true;
                transient.show_all_augments = true;
                transient.skill_route_open = false;
            }
            PreviewScenario::V070EnCustomLocale | PreviewScenario::V070UpdateAvailableEn => {
                session.set_skill_mode(&midway_db, MidwaySectionMode::Custom);
                transient.kits_open = true;
                transient.augments_open = false;
                transient.skill_route_open = true;
            }
            PreviewScenario::V070UpdateAvailableZh
            | PreviewScenario::V071AboutUpdateZh
            | PreviewScenario::V071AboutUpdateEn => {
                transient.kits_open = true;
                transient.augments_open = true;
                transient.skill_route_open = false;
            }
            PreviewScenario::V071LegionAugments => {
                session.select_hero(&midway_db, "npc_dota_hero_legion_commander");
                session.select_archetype_id(&midway_db, "legion_commander_legion_commander_moment");
                transient.kits_open = false;
                transient.augments_open = true;
                transient.show_all_augments = true;
                transient.skill_route_open = false;
            }
            PreviewScenario::V071HoodwinkCustomUtility
            | PreviewScenario::V071HoodwinkCustomPhysical
            | PreviewScenario::V071HoodwinkCustomMagic
            | PreviewScenario::V071HoodwinkCustomFrontline => {
                session.select_hero(&midway_db, "npc_dota_hero_hoodwink");
                session.select_archetype_id(&midway_db, "hoodwink_phys_acorn");
                session.set_items_mode(&midway_db, MidwaySectionMode::Custom);
                session.other_category = match scenario {
                    PreviewScenario::V071HoodwinkCustomUtility => OtherCategory::Utility,
                    PreviewScenario::V071HoodwinkCustomPhysical => OtherCategory::Physical,
                    PreviewScenario::V071HoodwinkCustomMagic => OtherCategory::Magic,
                    _ => OtherCategory::Frontline,
                };
                transient.kits_open = true;
                transient.augments_open = false;
                transient.skill_route_open = false;
            }
            PreviewScenario::HdrHoodwinkCollapsed => {
                session.select_hero(&midway_db, "npc_dota_hero_hoodwink");
                session.select_archetype_id(&midway_db, "hoodwink_phys_acorn");
                if let Some(first_id) = session
                    .board
                    .active_kit()
                    .and_then(|k| k.slots.first())
                    .map(|s| s.item_id.clone())
                {
                    session.bag = vec![first_id];
                    session.recompute(&midway_db, 0);
                }
                transient.kits_open = false;
                transient.augments_open = false;
                transient.skill_route_open = false;
            }
            PreviewScenario::HdrHoodwinkOpen3 => {
                session.select_hero(&midway_db, "npc_dota_hero_hoodwink");
                session.select_archetype_id(&midway_db, "hoodwink_phys_acorn");
                session.set_skill_mode(&midway_db, MidwaySectionMode::Custom);
                transient.kits_open = false;
                transient.augments_open = false;
                transient.skill_route_open = true;
            }
            PreviewScenario::HdrLegionKitCollapsed | PreviewScenario::HdrPtCollapsed => {
                session.select_hero(&midway_db, "npc_dota_hero_legion_commander");
                session.select_archetype_id(&midway_db, "legion_commander_legion_commander_moment");
                if let Some(first_id) = session
                    .board
                    .active_kit()
                    .and_then(|k| k.slots.first())
                    .map(|s| s.item_id.clone())
                {
                    session.bag = vec![first_id];
                    session.recompute(&midway_db, 0);
                }
                transient.kits_open = false;
                transient.augments_open = false;
                transient.skill_route_open = false;
            }
            PreviewScenario::HdrLegionCustomStarred => {
                session.select_hero(&midway_db, "npc_dota_hero_legion_commander");
                session.select_archetype_id(&midway_db, "legion_commander_legion_commander_moment");
                session.set_items_mode(&midway_db, MidwaySectionMode::Custom);
                let opt_ids: Vec<String> = session
                    .board
                    .all_optional_items()
                    .into_iter()
                    .take(6)
                    .map(|it| it.item_id.clone())
                    .collect();
                if let Some(first_id) = opt_ids.first() {
                    session.bag = vec![first_id.clone()];
                }
                for id in &opt_ids {
                    session.toggle_star(&midway_db, id);
                }
                session.set_augments_mode(&midway_db, MidwaySectionMode::Custom);
                let sample_augs: Vec<String> = midway_db
                    .raw
                    .affixes
                    .iter()
                    .filter(|a| a.hero == "npc_dota_hero_legion_commander" && a.pool == "Ability")
                    .take(6)
                    .map(|a| a.short.clone())
                    .collect();
                for a in sample_augs {
                    session.toggle_augment_star(&midway_db, &a);
                }
                transient.kits_open = false;
                transient.augments_open = false;
                transient.skill_route_open = false;
            }
            PreviewScenario::RankedBpParity => {}
            PreviewScenario::V079EnFocusFlexEndgame | PreviewScenario::V079ZhFocusFlexEndgame => {
                session.select_hero(&midway_db, "npc_dota_hero_lina");
                session.lives = Some(1);
                session.round = 12;
                session.gold = 3450;
                session.live_match_active = true;
                if let Some(kit0) = session.board.active_kit().cloned() {
                    session.bag = kit0
                        .slots
                        .iter()
                        .take(4)
                        .map(|s| s.item_id.clone())
                        .collect();
                }
                session.recompute(&midway_db, 0);
                // Ensure dynamic survival flex slots are populated for visual verification
                if !session.board.dynamic_slots.triggered_survival_flex {
                    session.board.dynamic_slots.triggered_survival_flex = true;
                    session.board.dynamic_slots.survival_flex_slots = vec![
                        "item_black_king_bar".into(),
                        "item_wind_waker".into(),
                    ];
                }
                session.expanded_kit_idx = Some(0);
                transient.kits_open = true;
                transient.augments_open = false;
                transient.skill_route_open = false;
                transient.perk_tree_open = false;
                transient.focused_slot_idx = if matches!(scenario, PreviewScenario::V079EnFocusFlexEndgame) {
                    2
                } else {
                    3
                };
            }
            PreviewScenario::V079EnPerkTree48 | PreviewScenario::V079ZhPerkTree48 => {
                session.select_hero(&midway_db, "npc_dota_hero_lina");
                session.lives = Some(2);
                session.round = 8;
                session.recompute(&midway_db, 0);
                transient.kits_open = false;
                transient.augments_open = false;
                transient.skill_route_open = false;
                transient.perk_tree_open = true;
            }
            PreviewScenario::V0710ZhAuraSwap | PreviewScenario::V0710EnAuraSwap => {
                // Keeper of the Light #1 kit has both Ristul's Devotion (lifesteal) and Boots of Bearing (endurance).
                // Mark `lifesteal` as owned by teammate -> Slot 0 auto-swaps to #1 flex replacement (`⇄ 恢复`/`⇄ Undo`)
                // while Boots of Bearing displays the normal `队友已出`/`Ally Aura` button side-by-side.
                session.select_hero(&midway_db, "npc_dota_hero_keeper_of_the_light");
                session.lives = Some(3);
                session.round = 10;
                session.gold = 3615;
                session.live_match_active = true;
                session.toggle_teammate_aura(&midway_db, "lifesteal");
                session.expanded_kit_idx = Some(0);
                transient.kits_open = true;
                transient.augments_open = false;
                transient.skill_route_open = false;
                transient.perk_tree_open = false;
                transient.focused_slot_idx = 0;
            }
        }

        // Populate a realistic Ranked All Pick draft for Mode 1 parity check.
        let mut draft = DraftState {
            mode: DraftMode::AllPick,
            sync_source: SyncSource::GsiPlayer,
            ..Default::default()
        };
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
            update_state,
            show_about_modal,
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
        let update_state = &self.update_state;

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
                update_state,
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
        let footer = render_footer_status(
            self.lang,
            true,
            &status_left,
            None,
            update_state,
            &theme,
            |_, _, _| {},
        );

        let mut inner = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(top_bar)
            .child(body)
            .child(footer);

        if self.show_about_modal {
            inner = inner.child(render_about_modal(
                self.lang,
                update_state,
                &self.assets,
                &theme,
                |_, _, _| {},
            ));
        }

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
                    cx.update(|cx| cx.quit());
                    return;
                }
            };
            cx.update(|cx| cx.activate(true));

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
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
