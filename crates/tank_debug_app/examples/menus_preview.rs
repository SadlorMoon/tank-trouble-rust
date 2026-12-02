#[path = "../src/menus.rs"]
mod menus;

// 让 Cargo 以独立目标检查菜单提供给主程序的公开接口。
pub use menus::{
    CrateSpawnSpeed, GameMode, GamePreferences, MenuEvent, MenuFont, MenuKey, MenuOverlayState,
    MenuPainter, NameTag, Participant, RoundSummary,
};

use std::{
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
};

use tank_core::config::{MOVIEHEIGHT, MOVIEWIDTH};
use tank_core::{Battle, BattleSettings, Cell, Maze, Point, TankId, TankInput, TankPose};
use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};
use ttf_parser::Face;

const SCALE: f32 = 2.0;
const IDLE: [TankInput; 2] = [TankInput {
    forward: false,
    backward: false,
    left: false,
    right: false,
    fire: false,
}; 2];
const PREVIEW_TRANSFORM: Transform = Transform {
    sx: SCALE,
    sy: SCALE,
    kx: 0.0,
    ky: 0.0,
    tx: 0.0,
    ty: 0.0,
};

fn system_font() -> io::Result<MenuFont> {
    let mut candidates = Vec::new();
    if let Some(windows) = env::var_os("WINDIR") {
        let fonts = PathBuf::from(windows).join("Fonts");
        candidates.extend(["msyhbd.ttc", "msyh.ttc", "simhei.ttf"].map(|name| fonts.join(name)));
    }
    candidates.extend([
        PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"),
        PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
        PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
    ]);
    candidates
        .iter()
        .find_map(|path| {
            let data = fs::read(path).ok()?;
            let face = Face::parse(&data, 0).ok()?;
            MenuFont::from_face(&face)
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到可绘制菜单的简体中文字体"))
}

fn pixmap() -> Pixmap {
    Pixmap::new(MOVIEWIDTH * SCALE as u32, MOVIEHEIGHT * SCALE as u32).unwrap()
}

fn rect(image: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, rgb: u32) {
    let mut paint = Paint::default();
    paint.set_color_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255);
    image.fill_rect(
        Rect::from_xywh(x, y, w, h).unwrap(),
        &paint,
        PREVIEW_TRANSFORM,
        None,
    );
}

fn preview_position(id: TankId) -> Option<Point> {
    [Point::new(207.0, 99.0), Point::new(485.0, 99.0)]
        .get(id)
        .copied()
}

fn corridor() -> (Maze, [TankPose; 2]) {
    let maze = Maze::from_passages(
        16,
        1,
        &(0..15)
            .map(|x| (Cell::new(x, 0), Cell::new(x + 1, 0)))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let spawns = [
        TankPose::new(maze.cell_center(Cell::new(6, 0)).unwrap(), 90.0),
        TankPose::new(maze.cell_center(Cell::new(7, 0)).unwrap(), 270.0),
    ];
    (maze, spawns)
}

fn settle_battle(battle: &mut Battle, mutual: bool) -> Result<(), tank_core::BattleError> {
    let fire = TankInput {
        fire: true,
        ..TankInput::default()
    };
    battle.step(&[fire, if mutual { fire } else { IDLE[1] }])?;
    for _ in 0..175 {
        if battle.phase().frozen() {
            break;
        }
        battle.step(&IDLE)?;
    }
    Ok(())
}

fn round_preview(font: &MenuFont) -> Result<Pixmap, Box<dyn Error>> {
    let mut image = pixmap();
    image.fill(Color::from_rgba8(234, 239, 232, 255));
    for (x, mutual, summary) in [
        (34.0, false, RoundSummary::Winner(0)),
        (354.0, true, RoundSummary::Draw),
    ] {
        let (maze, spawns) = corridor();
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns)?;
        let mut state = MenuOverlayState::default();
        state.start_match(GameMode::LocalTwo, &battle.snapshot());
        settle_battle(&mut battle, mutual)?;
        let snapshot = battle.snapshot();
        if state.round_summary(&snapshot) != Some(summary) {
            return Err(io::Error::other("预览对战未产生预期的结算结果").into());
        }
        rect(&mut image, x, 28.0, 304.0, 172.0, 0xD8E2D6);
        rect(&mut image, x, 198.0, 304.0, 2.0, 0x94A59B);
        let transform = PREVIEW_TRANSFORM.pre_translate(x + 152.0 - 346.0, 24.0);
        MenuPainter::new(&mut image, font, transform).draw_round_summary(&state, &snapshot);
    }
    for (mode, elapsed, origin_y) in [
        (GameMode::LocalTwo, 49, 215.0),
        (GameMode::LaikaDuel, 54, 335.0),
    ] {
        let mut battle = GamePreferences::default().new_random_battle(mode, None, 219)?;
        let mut state = MenuOverlayState::default();
        state.start_match(mode, &battle.snapshot());
        for _ in 0..elapsed {
            battle.step(&IDLE)?;
        }
        let snapshot = battle.snapshot();
        let origin = Point::new(0.0, origin_y);
        rect(
            &mut image,
            34.0,
            origin_y as f32 + 15.0,
            624.0,
            110.0,
            0xD8E2D6,
        );
        rect(
            &mut image,
            34.0,
            origin_y as f32 + 123.0,
            624.0,
            2.0,
            0x94A59B,
        );
        for (id, player) in mode.participants().iter().enumerate() {
            let point = preview_position(id).unwrap();
            let x = point.x as f32;
            let y = (point.y + origin.y) as f32;
            rect(&mut image, x - 14.0, y - 10.0, 28.0, 20.0, 0x1F3029);
            rect(&mut image, x - 8.0, y - 8.0, 16.0, 16.0, player.rgb);
            rect(&mut image, x - 2.0, y - 16.0, 4.0, 12.0, player.rgb);
        }
        MenuPainter::new(&mut image, font, PREVIEW_TRANSFORM).draw_name_tags(
            &state,
            &snapshot,
            origin,
            preview_position,
        );
    }
    Ok(image)
}

fn main() -> Result<(), Box<dyn Error>> {
    let font = system_font()?;
    let mut state = MenuOverlayState::default();
    let mut mode_image = pixmap();
    MenuPainter::new(&mut mode_image, &font, PREVIEW_TRANSFORM).draw_mode_menu(&state);

    state.key(MenuKey::ToggleSettings);
    state.click(287.0, 195.5); // 破片弹
    state.click(287.0, 323.5); // 地雷
    let mut settings_image = pixmap();
    MenuPainter::new(&mut settings_image, &font, PREVIEW_TRANSFORM).draw_settings_panel(&state);

    let round_image = round_preview(&font)?;
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("菜单示例位于工作区的 crates/tank_debug_app 下");
    let directory = workspace.join("target/menus_preview");
    fs::create_dir_all(&directory)?;
    println!("{}", directory.display());
    for (name, image) in [
        ("mode_menu.png", mode_image),
        ("settings_panel.png", settings_image),
        ("round_summary.png", round_image),
    ] {
        image.save_png(directory.join(name))?;
    }
    Ok(())
}

#[cfg(test)]
mod menus_tests {
    use super::*;

    use std::num::NonZeroUsize;
    use tank_core::{EquipmentKind, GameRng, SplitMix64, WeaponKind};
    const ZERO: Point = Point::new(0.0, 0.0);

    #[test]
    fn preferences_preserve_bounds_and_original_multiplier_semantics() {
        let mut preferences = GamePreferences::default();
        assert_eq!(preferences.battle_settings(), BattleSettings::default());
        assert_eq!(preferences.max_crates(), 3);
        assert_eq!(preferences.enabled_weapons().count(), 7);
        preferences.set_max_bullets(0);
        assert_eq!(preferences.max_bullets(), 1);
        preferences.set_max_bullets(u8::MAX);
        preferences.set_max_crates(u8::MAX);
        preferences.use_smooth_collision = false;
        assert_eq!(preferences.max_crates(), 6);
        assert_eq!(
            preferences.battle_settings(),
            BattleSettings {
                max_bullets: 10,
                use_smooth_collision: false
            }
        );

        let mut base_rng = SplitMix64::new(21);
        let first_base = 350.0 + f64::from(base_rng.rand_int(200));
        let second_base = 350.0 + f64::from(base_rng.rand_int(200)) + 2000.0 / 25.0;
        for (speed, multiplier) in [
            (CrateSpawnSpeed::Quarter, 0.25),
            (CrateSpawnSpeed::Half, 0.5),
            (CrateSpawnSpeed::Normal, 1.0),
            (CrateSpawnSpeed::Double, 2.0),
            (CrateSpawnSpeed::Brawl, 0.05),
        ] {
            preferences.crate_spawn_speed = speed;
            let mut rng = SplitMix64::new(21);
            assert_eq!(
                preferences.crate_spawn_delay(&mut rng, None),
                first_base * multiplier
            );
            assert_eq!(
                preferences.crate_spawn_delay(&mut rng, NonZeroUsize::new(25)),
                second_base * multiplier
            );
        }
    }

    #[test]
    fn mode_selection_and_settings_share_keyboard_and_pointer_state() {
        let mut state = MenuOverlayState::default();
        assert!(state.pauses_battle());
        assert_eq!(state.key(MenuKey::Escape), MenuEvent::Consumed);
        assert!(state.pauses_battle());
        assert_eq!(state.click(565.0, 37.0), MenuEvent::Consumed);
        assert_eq!(state.key(MenuKey::ModeNumber(4)), MenuEvent::Consumed);
        state.click(275.0, 129.0); // 全部关闭
        state.click(284.0, 163.0); // 激光
        state.click(583.0, 165.0); // 普通弹加一
        state.click(498.0, 203.0); // 箱子减一
        state.click(565.0, 275.0); // 快速乱斗
        state.click(578.0, 319.0); // 平滑碰撞
        state.click(578.0, 359.0); // 随机开局
        assert_eq!(*state.preferences(), GamePreferences::default());
        let MenuEvent::ApplySettings(saved) = state.key(MenuKey::Enter) else {
            panic!("应用设置")
        };
        assert_eq!(
            saved.enabled_weapons().collect::<Vec<_>>(),
            [WeaponKind::Laser]
        );
        assert_eq!((saved.max_bullets(), saved.max_crates()), (6, 2));
        assert_eq!(saved.crate_spawn_speed, CrateSpawnSpeed::Brawl);
        assert!(!saved.use_smooth_collision && saved.random_opening);
        assert_eq!(state.preferences(), &saved);
        for invalid in [0, 5, u8::MAX] {
            assert_eq!(state.key(MenuKey::ModeNumber(invalid)), MenuEvent::Consumed);
        }

        for (number, mode, x, y, bots) in [
            (1, GameMode::VersusLaika, 215.0, 200.0, 1),
            (2, GameMode::LocalTwo, 475.0, 200.0, 0),
            (3, GameMode::LocalThree, 215.0, 300.0, 0),
            (4, GameMode::LaikaDuel, 475.0, 300.0, 2),
        ] {
            assert_eq!(
                state.key(MenuKey::ModeNumber(number)),
                MenuEvent::StartMatch(mode)
            );
            assert_eq!(state.click(x, y), MenuEvent::StartMatch(mode));
            assert_eq!(
                mode.participants()
                    .iter()
                    .filter(|player| player.is_ai)
                    .count(),
                bots
            );
        }

        let battle = saved
            .new_random_battle(GameMode::LaikaDuel, None, 1)
            .unwrap();
        state.start_match(GameMode::LaikaDuel, &battle.snapshot());
        assert!(!state.pauses_battle());
        assert_eq!(state.key(MenuKey::ModeNumber(1)), MenuEvent::Ignored);
        state.click(655.0, 445.0);
        state.click(148.0, 408.0); // 恢复默认
        state.key(MenuKey::Escape);
        assert_eq!(state.preferences(), &saved);
        assert!(!state.pauses_battle());
        state.key(MenuKey::ToggleSettings);
        state.click(148.0, 408.0);
        assert_eq!(state.click(262.0, 408.0), MenuEvent::Consumed);
        assert_eq!(state.preferences(), &saved);
        assert!(!state.pauses_battle());
        state.key(MenuKey::ToggleSettings);
        state.click(148.0, 408.0);
        assert_eq!(
            state.click(530.0, 408.0),
            MenuEvent::ApplySettings(GamePreferences::default())
        );
        assert_eq!(state.key(MenuKey::ToggleModes), MenuEvent::Consumed);
        assert_eq!(
            state.key(MenuKey::Enter),
            MenuEvent::StartMatch(GameMode::LaikaDuel)
        );
        assert_eq!(
            state.click(320.0, 381.0),
            MenuEvent::StartMatch(GameMode::LaikaDuel)
        );
        assert_eq!(state.key(MenuKey::Escape), MenuEvent::Consumed);
        assert!(!state.pauses_battle());
        state.key(MenuKey::ToggleModes);
        assert_eq!(state.click(516.0, 381.0), MenuEvent::Consumed);
        assert!(!state.pauses_battle());
    }

    #[test]
    fn weapon_bulk_toggle_commits_all_seven_in_both_directions() {
        let mut state = MenuOverlayState::default();
        state.key(MenuKey::ToggleSettings);
        assert_eq!(state.click(265.0, 129.0), MenuEvent::Consumed);
        assert_eq!(state.preferences().enabled_weapons().count(), 7);
        assert!(matches!(
            state.key(MenuKey::ToggleSettings),
            MenuEvent::ApplySettings(prefs) if prefs.enabled_weapons().next().is_none()
        ));
        for weapon in WeaponKind::IMPLEMENTED_SPECIALS {
            assert!(!state.preferences().weapon_enabled(weapon), "{weapon:?}");
        }

        state.key(MenuKey::ToggleSettings);
        state.click(265.0, 129.0);
        assert!(matches!(
            state.key(MenuKey::Enter),
            MenuEvent::ApplySettings(prefs) if prefs.enabled_weapons().count() == 7
        ));
        for weapon in WeaponKind::IMPLEMENTED_SPECIALS {
            assert!(state.preferences().weapon_enabled(weapon), "{weapon:?}");
        }
    }

    #[test]
    fn deterministic_opening_respects_weapon_pool_and_can_disable_crates() {
        let mut preferences = GamePreferences::default();
        preferences.set_all_weapons(false);
        preferences.set_weapon_enabled(WeaponKind::Bullet, true);
        assert!(!preferences.weapon_enabled(WeaponKind::Bullet));
        preferences.set_weapon_enabled(WeaponKind::Mine, true);
        let mode = GameMode::LocalThree;
        let ordinary = preferences.new_random_battle(mode, None, 17).unwrap();
        assert_eq!(ordinary.tanks().len(), 3);
        assert_eq!(ordinary.enabled_specials(), &[WeaponKind::Mine]);
        assert!(ordinary
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet));

        preferences.random_opening = true;
        preferences.set_max_crates(0);
        let mut random = preferences.new_random_battle(mode, None, 17).unwrap();
        assert!(random
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Mine));
        assert!(random.enabled_specials().is_empty());
        assert!(!random.debug_spawn_crate());
        random.restart_round().unwrap();
        preferences.configure_new_round(&mut random, 17);
        assert!(random
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Mine));

        preferences.crate_spawn_speed = CrateSpawnSpeed::Brawl;
        let mut saw_toro = false;
        let mut saw_shield = false;
        for seed in 1..=40 {
            let a = preferences.new_random_battle(mode, None, seed).unwrap();
            let b = preferences.new_random_battle(mode, None, seed).unwrap();
            for (tank, repeat) in a.tanks().iter().zip(b.tanks()) {
                assert_eq!(tank.weapon(), repeat.weapon());
                assert_eq!(tank.equipment(), repeat.equipment());
                if tank.equipment() == Some(EquipmentKind::ElToro) {
                    assert_eq!(tank.weapon(), WeaponKind::Bullet);
                    saw_toro = true;
                } else {
                    assert_eq!(tank.weapon(), WeaponKind::Mine);
                    saw_shield |= tank.equipment() == Some(EquipmentKind::Shield);
                }
            }
        }
        assert!(saw_toro && saw_shield);
        preferences.set_all_weapons(false);
        let empty = preferences.new_random_battle(mode, None, 17).unwrap();
        assert!(empty
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet && tank.equipment().is_none()));
    }

    #[test]
    fn tags_track_interpolated_positions_and_restart_at_each_round() {
        let mode = GameMode::LaikaDuel;
        let mut battle = GamePreferences::default()
            .new_random_battle(mode, None, 47)
            .unwrap();
        let mut state = MenuOverlayState::default();
        state.start_match(mode, &battle.snapshot());
        let offset = Point::new(12.0, 14.0);
        for tick in 0_u64..=61 {
            let snapshot = battle.snapshot();
            state.observe_snapshot(&snapshot);
            let tags: Vec<_> = state
                .name_tags(&snapshot, offset, |_| {
                    Some(Point::new(150.0 + tick as f64, 0.0))
                })
                .collect();
            if tick < 59 {
                assert_eq!(tags.len(), 2);
                assert_eq!(tags[0].participant.name, "Laika 1");
                assert_eq!(tags[1].participant.name, "Laika");
                assert_eq!(tags[0].center, Point::new(162.0 + tick as f64, 15.0));
                let expected = [230, 204, 179, 153, 128, 102, 77, 51, 26];
                assert_eq!(
                    tags[0].opacity,
                    if tick < 50 {
                        255
                    } else {
                        expected[(tick - 50) as usize]
                    }
                );
            } else {
                assert!(tags.is_empty());
            }
            battle.step(&IDLE).unwrap();
        }
        let stale = battle.snapshot();
        battle.restart_round().unwrap();
        let next = battle.snapshot();
        state.observe_snapshot(&next);
        state.observe_snapshot(&stale);
        let tags: Vec<_> = state.name_tags(&next, ZERO, |_| None).collect();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].opacity, 255);
        assert_eq!(tags[0].center.x, next.tanks()[0].pose.position.x);
        assert_eq!(state.name_tags(&stale, ZERO, |_| None).count(), 0);
    }

    #[test]
    fn destroyed_tag_disappears_in_its_hit_tick_and_winner_appears_after_settlement() {
        let (maze, spawns) = corridor();
        let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
        let mut state = MenuOverlayState::default();
        state.start_match(GameMode::VersusLaika, &battle.snapshot());
        let fire = TankInput {
            fire: true,
            ..TankInput::default()
        };
        battle.step(&[fire, IDLE[1]]).unwrap();
        for _ in 0..49 {
            battle.step(&IDLE).unwrap();
            let snapshot = battle.snapshot();
            if !snapshot.tanks()[1].alive {
                assert_eq!(
                    state
                        .name_tags(&snapshot, ZERO, |_| None)
                        .map(|tag| tag.participant.name)
                        .collect::<Vec<_>>(),
                    ["玩家 1"]
                );
                assert_eq!(state.round_summary(&snapshot), None);
                for _ in 0..125 {
                    battle.step(&IDLE).unwrap();
                    if battle.snapshot().frozen() {
                        break;
                    }
                }
                assert_eq!(
                    state.round_summary(&battle.snapshot()),
                    Some(RoundSummary::Winner(0))
                );
                return;
            }
        }
        panic!("目标应在浮标全亮期间被击中");
    }

    #[test]
    fn round_summary_draws_the_winner_and_draw_only_during_settlement() {
        let font = system_font().unwrap();
        let render = |state: &MenuOverlayState, snapshot: &tank_core::RenderSnapshot| {
            let mut image = pixmap();
            MenuPainter::new(&mut image, &font, PREVIEW_TRANSFORM)
                .draw_round_summary(state, snapshot);
            image
        };
        let is_empty = |image: &Pixmap| image.pixels().iter().all(|pixel| pixel.alpha() == 0);
        for (mutual, expected, badge_color) in [
            (false, RoundSummary::Winner(0), (188, 233, 160)),
            (true, RoundSummary::Draw, (188, 208, 218)),
        ] {
            let (maze, spawns) = corridor();
            let mut battle = Battle::new(maze, BattleSettings::default(), &spawns).unwrap();
            let mut state = MenuOverlayState::default();
            let opening = battle.snapshot();
            state.start_match(GameMode::LocalTwo, &opening);
            assert!(is_empty(&render(&state, &opening)));

            settle_battle(&mut battle, mutual).unwrap();
            let settled = battle.snapshot();
            assert_eq!(state.round_summary(&settled), Some(expected));
            let image = render(&state, &settled);
            let badge = image.pixel(510, 154).unwrap();
            assert_eq!((badge.red(), badge.green(), badge.blue()), badge_color);
            let has_label = (146..202).any(|y| {
                (560..890).any(|x| {
                    let pixel = image.pixel(x, y).unwrap();
                    (pixel.red(), pixel.green(), pixel.blue()) == (242, 247, 244)
                })
            });
            assert!(has_label);

            state.key(MenuKey::ToggleSettings);
            assert!(is_empty(&render(&state, &settled)));
            state.key(MenuKey::Escape);
            state.key(MenuKey::ToggleModes);
            assert!(is_empty(&render(&state, &settled)));
            state.key(MenuKey::Escape);

            battle.restart_round().unwrap();
            let next = battle.snapshot();
            state.observe_snapshot(&next);
            assert!(is_empty(&render(&state, &next)));
            assert!(is_empty(&render(&state, &settled)));
        }
    }

    #[test]
    fn rendering_places_visible_glyphs_over_track_centers() {
        let font = system_font().unwrap();
        let mode = GameMode::LocalTwo;
        let battle = GamePreferences::default()
            .new_random_battle(mode, None, 17)
            .unwrap();
        let snapshot = battle.snapshot();
        let mut state = MenuOverlayState::default();
        let origin = Point::new(0.0, 50.0);
        state.start_match(mode, &snapshot);
        let mut image = pixmap();
        MenuPainter::new(&mut image, &font, PREVIEW_TRANSFORM).draw_name_tags(
            &state,
            &snapshot,
            origin,
            preview_position,
        );
        for tag in state.name_tags(&snapshot, origin, preview_position) {
            let green = tag.participant.rgb == 0x00FF00;
            let xs = image
                .pixels()
                .iter()
                .enumerate()
                .filter_map(|(index, pixel)| {
                    let channel = if green { pixel.green() } else { pixel.red() };
                    (channel > 110).then_some(index as u32 % image.width())
                });
            let min = xs.clone().min().unwrap();
            let max = xs.max().unwrap();
            assert!(max - min > 35);
            let rendered_center = (min + max) as f32 / 2.0;
            assert!((rendered_center - tag.center.x as f32 * SCALE).abs() <= 2.0);
        }
        MenuPainter::new(&mut image, &font, PREVIEW_TRANSFORM).draw_settings_gear(&state);
        assert_eq!(image.pixel(1310, 890).unwrap().alpha(), 255);
    }
}
