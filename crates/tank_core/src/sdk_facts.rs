//! Contract for the public SDK guide. The expected section is the shipped Chinese
//! Markdown, not a second numeric fixture. To inspect the calculated section:
//! SDK_PRINT_FACTS=1 cargo test -p tank_core sdk_guide_matches_engine -- --nocapture
use crate::battle::{AFTERMATH_TICKS, FROZEN_TICKS};
use crate::bullet::{
    Bullet, BULLET_DEADLY_DELAY, BULLET_LIFETIME, BULLET_MUZZLE_OFFSET, BULLET_SUBSTEPS,
};
use crate::config::{scale_for_grid, HEIGHTTOBOTTOM, MOVIEHEIGHT, MOVIEWIDTH};
use crate::tank::{
    FORWARD_SPEED, HULL_HALF_HEIGHT, HULL_HALF_WIDTH, REVERSE_SPEED, SMOOTH_ROUNDS, STEPS,
    TANK_SCALE_FACTOR, TURN_SPEED_DEG,
};
use crate::{
    Battle, BattleSettings, CrateSettings, Hit, Maze, Point, RoundPhase, Tank, TankInput, TankPose,
    WallHitQuery, WeaponKind,
};
use std::fmt::Write as _;

const START: &str = "<!-- sdk-facts:start -->";
const END: &str = "<!-- sdk-facts:end -->";

fn world(w: u32, h: u32, spawns: &[(f64, f64, f64)]) -> Battle {
    let maze = Maze::from_wall_segments(w, h, &[]).unwrap();
    let poses: Vec<_> = spawns
        .iter()
        .map(|&(x, y, a)| TankPose::new(Point::new(x, y), a))
        .collect();
    Battle::new_with_options(
        maze,
        BattleSettings::default().with_crates(CrateSettings::new(0, 1.0)),
        &poses,
    )
    .unwrap()
}

fn grid_and_geometry(out: &mut String) {
    let (w, h) = (5, 4);
    let s = scale_for_grid(w, h).unwrap();
    let maze = Maze::from_wall_segments(w, h, &[[s, s, s, s * 2.0]]).unwrap();
    let half = maze.wall_thickness() / 2.0;
    assert_eq!(half, (s / 16.0).floor());
    let geom = maze.drawn_walls();
    let x = s.floor() + half;
    let y = (2.0 * s).floor() + half;
    assert!(geom.hit_wall(x, y));
    assert!(!geom.hit_wall(x + 0.001, y));
    assert!(!geom.hit_wall(x, y + 0.001));
    let width = MOVIEWIDTH;
    let height = MOVIEHEIGHT - HEIGHTTOBOTTOM;
    for (cw, ch) in [(w, h), (11, 4), (4, 11), (64, 1)] {
        assert_eq!(
            scale_for_grid(cw, ch).unwrap(),
            (f64::from(width) / (f64::from(cw) + 0.125))
                .min(f64::from(height) / (f64::from(ch) + 0.125))
        );
    }
    let thin = Maze::from_wall_segments(64, 1, &[]).unwrap();
    assert_eq!(thin.wall_thickness(), 0.0);
    let far = thin.scale() * 64.0;
    assert!(thin.drawn_walls().hit_wall(far, thin.scale() / 2.0));
    assert!(!thin.drawn_walls().hit_wall(far.floor(), thin.scale() / 2.0));
    writeln!(out,"**比例与墙。** 格宽 `S = min({width}/(width+0.125), {height}/(height+0.125))`。全墙厚 `2 × floor(S/16)`。有宽度的实体碰撞墙先把线段的两个端点各坐标向下取整，再把轴对齐包围盒的四边各向外扩半墙厚，含边界；不是圆头。墙厚为零时保留未取整的中心线。例：{w}×{h} 格，S={s:.6}，半墙厚 {half}，内竖墙 (S,S)→(S,2S) 的最右/下边界为 x={x}、y={y}。输入观测的逻辑墙段不必先取整。\n").unwrap();

    let tank = Tank::new(0, TankPose::new(Point::new(0.0, 0.0), 0.0), 100.0);
    let k = tank.tank_scale() / 100.0;
    assert_eq!(k, TANK_SCALE_FACTOR / 100.0);
    let profile = WeaponKind::Bullet.turret_outline();
    let ((tip_x, tip_y), (tip_right, _)) = (profile[0], profile[1]);
    let [min, max] = WeaponKind::Bullet.turret_bounds();
    assert!(tank.contains(tank.local_to_global(Point::new(0.0, tip_y))));
    assert!(!tank.contains(tank.local_to_global(Point::new(max.x, tip_y))));
    let probes = tank.collision_points();
    let front: Vec<_> = probes
        .iter()
        .filter(|p| p.y < -HULL_HALF_HEIGHT * tank.tank_scale())
        .collect();
    let (pl, pr) = (
        front[0].x / tank.tank_scale(),
        front[1].x / tank.tank_scale(),
    );
    let py = front[0].y / tank.tank_scale();
    assert_eq!(front.len(), 2);
    writeln!(out,"**普通坦克的尺寸。** 朝上、中心为原点，局部 x 向右、y 向下。以下局部长度乘 `{TANK_SCALE_FACTOR} × S / 100` 即世界长度。车身半宽 {HULL_HALF_WIDTH}、半长 {HULL_HALF_HEIGHT}，即 {:.5}S、{:.5}S；全宽/全长为 {:.5}S × {:.5}S。普通炮塔（含炮管）局部包围盒从 ({},{}) 到 ({},{})，炮口端横向范围 [{tip_x},{tip_right}]，管宽 {:.5}S，尖端距中心 {:.5}S。",HULL_HALF_WIDTH*k,HULL_HALF_HEIGHT*k,2.0*HULL_HALF_WIDTH*k,2.0*HULL_HALF_HEIGHT*k,min.x,min.y,max.x,max.y,(tip_right-tip_x)*k,-tip_y*k).unwrap();
    writeln!(out,"普通弹的受击区是车身矩形与当前炮塔**多边形轮廓**的并集，所以伸出车身的炮管能被击中，炮塔包围盒空角不算。开车撞墙则用离散探针，并不拿同一个轮廓碰墙：普通车有 {} 个探针，其中伸出车头的两点是 ({pl:.1},{py}) 与 ({pr:.1},{py})。换武器/装备后炮塔或前探针可能变化，不能通用普通炮管尺寸。\n",probes.len()).unwrap();
    writeln!(out,"**换装尺寸（局部单位，同一换算）。** 下表是未开火的各炮塔包围盒；实际受弹仍使用轮廓，多边形的空角不算。最后一列只列车身最前缘以外的前向撞墙探针，并非完整探针清单。\n\n| 车上武器 | 左上 | 右下 | 车身以外的前探针 |\n|:--|:--|:--|:--|").unwrap();
    for weapon in std::iter::once(WeaponKind::Bullet).chain(WeaponKind::IMPLEMENTED_SPECIALS) {
        let [lo, hi] = weapon.turret_bounds();
        let (points, count) = weapon.front_samples();
        let extra = points[..count]
            .iter()
            .filter(|p| p.y < -HULL_HALF_HEIGHT)
            .map(|p| format!("({:.3},{:.3})", p.x, p.y))
            .collect::<Vec<_>>();
        writeln!(
            out,
            "| {} | ({},{}) | ({},{}) | {} |",
            weapon.name(),
            lo.x,
            lo.y,
            hi.x,
            hi.y,
            if extra.is_empty() {
                "无".into()
            } else {
                extra.join("、")
            }
        )
        .unwrap();
    }
    writeln!(
        out,
        "遥控导弹出膛后车上是空托架；蛮牛另有独立车头轮廓和探针，不能沿用上表的满载炮塔。\n"
    )
    .unwrap();
}

fn additional_geometry(out: &mut String) {
    writeln!(out,"**贴墙探针全集（局部坐标）。** 与上面同一换算，按前、后、右、左顺序列全；护盾不替换炮塔，蛮牛使用自己的前缘，遥控弹发射后用空架。\n\n| 状态 | 点数 | (x,y) |\n|:--|--:|:--|").unwrap();
    let mut tank = Tank::new(0, TankPose::new(Point::new(0.,0.),0.),100.);
    let mut row = |name: &str, t: &Tank| {
        let pts = t.collision_points();
        let coords = pts.iter().map(|p| format!("({:.3},{:.3})",p.x/t.tank_scale(),p.y/t.tank_scale())).collect::<Vec<_>>();
        writeln!(out,"| {name} | {} | {} |",pts.len(),coords.join(" ")).unwrap();
    };
    for weapon in std::iter::once(WeaponKind::Bullet).chain(WeaponKind::IMPLEMENTED_SPECIALS) {
        tank.set_weapon(weapon);
        row(weapon.name(),&tank);
    }
    tank.set_weapon(WeaponKind::RcMissile);
    tank.missile_launched=true;
    row("遥控弹空架",&tank);
    tank.set_weapon(WeaponKind::Bullet);
    tank.equipment=crate::equipment::Equipment::from_sim_toro(crate::ToroPhase::Ready,1);
    row("蛮牛",&tank);
    let s=scale_for_grid(6,2).unwrap();
    let mut b=world(6,2,&[(2.*s,s,90.),(4.*s,s,270.)]);
    let go=TankInput{forward:true,..Default::default()};
    for _ in 0..80 {
        b.step(&[go,go]).unwrap();
        if b.tanks()[0].pose().position.x>b.tanks()[1].pose().position.x {break;}
    }
    assert!(b.tanks()[0].pose().position.x>b.tanks()[1].pose().position.x);
    writeln!(out,"\n**车与车**不互相阻挡，能直接穿过。空 6×2 场地，(2S,S) 向右与 (4S,S) 向左持续前进，第 {} 拍车心横坐标顺序反转。`trace_bullet.points` 是起点、反弹折点和终点（相邻重合点可省略），不是每拍的位置。\n",b.tick()).unwrap();
    let mut b=world(6,2,&[(s,s,90.),(5.*s,1.5*s,270.)]);
    assert!(b.debug_set_weapon(0,WeaponKind::RcMissile));
    writeln!(out,"**遥控弹。** 同一空场，(S,S) 朝右，另一车在 (5S,1.5S) 静止。命令角与实际速度方向不同，后者按 `atan2(vx, -vy)` 换算，正上为零、顺时针为正。下表为每拍执行后，未碰墙。\n\n| 拍 | 输入 | 命令角 ° | vx | vy | 速度方向 ° |\n|--:|:--|--:|--:|--:|--:|").unwrap();
    for i in 1..=6 {
        let input=TankInput{fire:i==1,right:i==2,..Default::default()};
        b.step(&[input,TankInput::default()]).unwrap();
        let p=b.snapshot().projectiles()[0];
        let v=p.velocity;
        let heading=v.x.atan2(-v.y).to_degrees().rem_euclid(360.);
        let cmd=match i {1=>"开火",2=>"右转",_=>"无"};
        writeln!(out,"| {i} | {cmd} | {:.3} | {:.6} | {:.6} | {heading:.3} |",p.angle_deg,v.x,v.y).unwrap();
    }
    out.push('\n');
}

fn motion(out: &mut String) {
    // The random tie-break is observable through the real steering method, not
    // inferred from the full turn constant (which would miss an altered fraction).
    struct Fixed(f64);
    impl crate::GameRng for Fixed {
        fn rand_01(&mut self) -> f64 {
            self.0
        }
        fn rand_int(&mut self, _: u32) -> u32 {
            unreachable!()
        }
    }
    let maze = Maze::from_wall_segments(3, 3, &[]).unwrap();
    let mut outcomes = Vec::new();
    for value in [0.25, 0.75] {
        let mut t = Tank::new(0, TankPose::new(Point::new(192., 192.), 0.), maze.scale());
        t.clear_sides(&maze.drawn_walls(), 1., 1., &mut Fixed(value));
        outcomes.push(t.pose().angle_deg);
    }
    assert_eq!(outcomes[0], -outcomes[1]);
    writeln!(out,"**一拍内的五键驾驶。** 每拍 {STEPS} 个子步，每步先转再按新朝向平移。右/左整拍转 ±{TURN_SPEED_DEG}°，单步 ±{}°；前进、倒车每拍分别是 {FORWARD_SPEED}、{REVERSE_SPEED} 倍 `S/50`。相反方向键的转量相抵；前进和倒车同时按时用两速度之差，不是停住。",TURN_SPEED_DEG/STEPS as f64).unwrap();
    writeln!(out,"先整拍试走，仅当拍末姿态的任一探针撞墙时才回起点逐子步重试：转后探针受阻撤销该转角，再平移，前进检查前探针/倒车查后探针，阻塞撤回该位移。若确实受阻且开启平滑，做 {SMOOTH_ROUNDS} 轮纠偏：末子步转角未变时清侧、清前后，仍撞则先撤角再撤位；每轮排除角上卡住。侧探针均不受阻时半步转向的符号来自实局 RNG（±{}°），沙盘只有中性种子，不承诺同向。没有受阻才在拍末吸附到最近 {TURN_SPEED_DEG}°；正好一半往增大角度吸附，吸附后若碰墙就撤回。\n",outcomes[0]).unwrap();
    let (w, h) = (3, 3);
    let s = scale_for_grid(w, h).unwrap();
    let (x, y) = (s * 1.5, s * 1.5);
    writeln!(out,"**固定输入 → 引擎位置/朝向**（世界单位，显示六位小数）。每行独立重置：{w}×{h}、S={s}、无内墙、无箱、另一车静止在 ({}, {})。每拍持续按表中五键，起点 ({x}, {y})。\n\n| 起始角 | 按键 | 拍数 | 末 x | 末 y | 末角 |\n|--:|:--|--:|--:|--:|--:|",s*2.5,s*2.5).unwrap();
    for (angle, mask, ticks, label) in [
        (0., 1u8, 1, "前"),
        (90., 2, 2, "后"),
        (0., 9, 3, "前+右"),
        (315., 4, 1, "左"),
        (5., 0, 1, "全松"),
    ] {
        let mut b = world(w, h, &[(x, y, angle), (s * 2.5, s * 2.5, 0.)]);
        for _ in 0..ticks {
            b.step(&[crate::decode_input(mask), TankInput::default()])
                .unwrap();
        }
        let p = b.tanks()[0].pose();
        writeln!(
            out,
            "| {angle}° | {label} | {ticks} | {:.6} | {:.6} | {:.6}° |",
            p.position.x, p.position.y, p.angle_deg
        )
        .unwrap();
    }
    writeln!(out).unwrap();
}

fn ball(out: &mut String) {
    let (w, h) = (3, 3);
    let s = scale_for_grid(w, h).unwrap();
    let (x, y) = (s * 1.5, s * 1.5);
    let mut b = world(w, h, &[(x, y, 0.), (s * 2.5, s * 2.5, 0.)]);
    let fire = TankInput {
        fire: true,
        ..TankInput::default()
    };
    writeln!(out,"**普通弹逐拍**。仍用上面场地，射手在 ({x},{y}) 朝北，首拍不移动只开火。炮口在本拍驾驶后的车心向前 {:.5}S。初始寿命 {BULLET_LIFETIME}，首次移动在下一拍；每个移动拍做 {BULLET_SUBSTEPS} 个子步，普通车受击在末子步结束点判定（不是扫过车体就一定命中）。\n\n| 拍末 tick | 输入 | 弹 x | 弹 y | ticks_left |\n|--:|:--|--:|--:|--:|",BULLET_MUZZLE_OFFSET).unwrap();
    for (i, input) in [fire, TankInput::default(), TankInput::default()]
        .into_iter()
        .enumerate()
    {
        b.step(&[input, TankInput::default()]).unwrap();
        let bullet = &b.bullets()[0];
        if i == 0 {
            assert_eq!(
                bullet.position(),
                Point::new(x, y - BULLET_MUZZLE_OFFSET * s)
            );
        }
        assert_eq!(bullet.ticks_left(), BULLET_LIFETIME - i as u32);
        writeln!(
            out,
            "| {} | {} | {:.6} | {:.6} | {} |",
            b.tick(),
            if i == 0 { "开火" } else { "全松" },
            bullet.position().x,
            bullet.position().y,
            bullet.ticks_left()
        )
        .unwrap();
    }
    let maze = Maze::from_wall_segments(1, 1, &[]).unwrap();
    let edge = maze.wall_thickness() / 2.;
    let s = maze.scale();
    let mut hits = Vec::new();
    let mut events = Vec::new();
    let t = Tank::new(0, TankPose::new(Point::new(s / 2., s / 2.), 0.), s);
    // Keep the ball on its owner for two steps to isolate launch immunity from spatial separation.
    let mut active = Bullet::from_sim(0, t.pose().position, Point::new(0., 0.), BULLET_LIFETIME);
    let mut tanks = [t];
    assert!(active.advance(&maze, &mut tanks, &mut hits, &mut events, None));
    assert!(hits.is_empty());
    assert!(!active.advance(&maze, &mut tanks, &mut hits, &mut events, None));
    assert_eq!(
        hits,
        [Hit {
            owner: 0,
            victim: 0
        }]
    );
    let t = Tank::new(0, TankPose::new(Point::new(s / 2., edge + 0.26 * s), 0.), s);
    let mut reflected = Bullet::fire(&t, &maze);
    hits.clear();
    events.clear();
    assert!(!reflected.advance(&maze, &mut [t], &mut hits, &mut events, None));
    assert_eq!(
        hits,
        [Hit {
            owner: 0,
            victim: 0
        }]
    );
    assert!(events
        .iter()
        .any(|e| matches!(e, crate::SimEvent::BulletBounced { .. })));
    writeln!(out,"\n若开火拍记作 F：F 只生成；F+1 首次移动，无反弹且无额外装备时只跳过对射手自己的受击判定，对其他车没有这层保护（普通弹致命延迟 {BULLET_DEADLY_DELAY}）。F+1 任一子步墙反弹或装备反射会立即解除离膛保护，那一拍末就可自中。F+2 起不再有离膛保护，仍可能有独立装备保护。近墙实例：单格北向射手 (S/2, 半墙厚+0.26S)，普通弹 F 生成、F+1 反弹自中。").unwrap();
    let start = edge + 1.;
    let v = -2.0 * BULLET_SUBSTEPS as f64;
    let mut c = Bullet::from_sim(
        0,
        Point::new(start, start),
        Point::new(v, v),
        BULLET_LIFETIME,
    );
    assert!(c.advance(&maze, &mut [], &mut vec![], &mut vec![], None));
    let p = c.position();
    let vel = c.velocity();
    assert_eq!(vel, Point::new(-v, -v));
    writeln!(out,"\n**墙角实步**：同一单格左上内角，tick 起点 ({start},{start})、整拍速度 ({v},{v})。斜向被挡后，从旧点分别试“仅反 x”和“仅反 y”；若只一种可走就用它，若两次同为可走或同为被挡则两轴都反。本例第一子步两次仍被挡，拍末 ({}, {})，速度 ({}, {})。\n",p.x,p.y,vel.x,vel.y).unwrap();
}

fn ending(out: &mut String) {
    let (w, h) = (4, 1);
    let s = scale_for_grid(w, h).unwrap();
    let fire = TankInput {
        fire: true,
        ..Default::default()
    };
    let idle = TankInput::default();
    let mut traces = Vec::new();
    for retaliates in [false, true] {
        let mut b = world(w, h, &[(1.5 * s, 0.5 * s, 90.), (2.5 * s, 0.5 * s, 270.)]);
        b.step(&[fire, idle]).unwrap();
        b.step(&[idle, if retaliates { fire } else { idle }])
            .unwrap();
        let mut killed = Vec::new();
        for _ in 0..300 {
            let report = b.step(&[idle, idle]).unwrap();
            if !report.hits.is_empty() {
                let RoundPhase::Aftermath { ticks_left } = b.phase() else {
                    panic!()
                };
                killed.push((b.tick(), ticks_left));
            }
            if b.phase().frozen() {
                break;
            }
        }
        assert!(matches!(b.phase(), RoundPhase::Frozen { .. }));
        traces.push((killed, b.tick(), b.scores().to_vec()));
    }
    let (first, solo_freeze, win) = &traces[0];
    let (both, draw_freeze, draw) = &traces[1];
    assert_eq!(win, &[1, 0]);
    assert_eq!(draw, &[0, 0]);
    let (a, rest) = first[0];
    let (second, reset) = both[1];
    assert_eq!(rest, reset);
    assert_eq!(*solo_freeze - a, rest.into());
    writeln!(out,"**残局按击毁拍计，不是单人开局的 {AFTERMATH_TICKS} 拍。** 末敌阵亡当拍已消耗倒计时的一拍，拍末还剩 {rest} 个可操作拍；若无新阵亡，再走 {rest} 拍进入冻结（初值 {FROZEN_TICKS}），此刻才按存活者/队伍计分。残局里再有阵亡则重新起算；最后双方都死，无人得分。\n\n例：空 {w}×{h} 横廊，两车中心 (1.5S,0.5S)、(2.5S,0.5S)，相向静止。左车第 1 拍开火，右车不还击：第 {a} 拍右车阵亡，第 {solo_freeze} 拍冻结，得分 {win:?}。若右车第 2 拍也开火：第 {second} 拍左车阵亡，余额重置为 {reset}，第 {draw_freeze} 拍冻结，得分 {draw:?}。").unwrap();
}

#[test]
fn sdk_guide_matches_engine() {
    let mut facts = String::new();
    grid_and_geometry(&mut facts);
    additional_geometry(&mut facts);
    motion(&mut facts);
    ball(&mut facts);
    ending(&mut facts);
    let doc = include_str!("../../../docs/BOT_SDK_4399_指南.md").replace("\r\n", "\n");
    let section = doc.split_once(START).unwrap().1.split_once(END).unwrap().0;
    if std::env::var_os("SDK_PRINT_FACTS").is_some() {
        println!("{START}\n{facts}{END}");
    }
    assert_eq!(
        section.trim(),
        facts.trim(),
        "SDK guide differs from engine; inspect SDK_PRINT_FACTS=1 output"
    );
}
