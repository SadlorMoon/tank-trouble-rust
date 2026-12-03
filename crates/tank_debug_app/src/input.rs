use std::{cell::RefCell, rc::Rc};

use minifb::{InputCallback, Key};
use tank_core::{Battle, EquipmentKind, Point, TankInput, TankPose, WeaponKind};

const PLAYER_KEYS: [[Key; 5]; 3] = [
    [Key::W, Key::S, Key::A, Key::D, Key::Space],
    [Key::Up, Key::Down, Key::Left, Key::Right, Key::M],
    [Key::I, Key::K, Key::J, Key::L, Key::O],
];

const WEAPON_KEYS: [Key; 8] = [
    Key::Key1,
    Key::Key2,
    Key::Key3,
    Key::Key4,
    Key::Key5,
    Key::Key6,
    Key::Key7,
    Key::Key8,
];

const SANDBOX_WEAPONS: [WeaponKind; 8] = [
    WeaponKind::Bullet,
    WeaponKind::Laser,
    WeaponKind::Frag,
    WeaponKind::Gatling,
    WeaponKind::Homing,
    WeaponKind::RcMissile,
    WeaponKind::DeathRay,
    WeaponKind::Mine,
];

enum SandboxAction {
    Weapon(WeaponKind),
    Equipment(EquipmentKind),
    Crate,
}

impl SandboxAction {
    fn from_key(key: Key) -> Option<Self> {
        match key {
            Key::Key9 => Some(Self::Equipment(EquipmentKind::ElToro)),
            Key::Key0 => Some(Self::Equipment(EquipmentKind::Shield)),
            Key::C => Some(Self::Crate),
            _ => WEAPON_KEYS
                .iter()
                .position(|&weapon_key| weapon_key == key)
                .map(|index| Self::Weapon(SANDBOX_WEAPONS[index])),
        }
    }
}

pub struct Keyboard {
    held: [bool; Key::Count as usize],
    blocked: [bool; Key::Count as usize],
    pressed: [usize; Key::Count as usize],
    player_keys: [[Key; 5]; 3],
    fire_presses: [usize; 3],
    last_fire: [bool; 3],
    sandbox: Vec<SandboxAction>,
    window_active: bool,
    round_frozen: bool,
    menu_open: bool,
    capturing_key: bool,
    captured_key: Option<Key>,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            held: [false; Key::Count as usize],
            blocked: [false; Key::Count as usize],
            pressed: [0; Key::Count as usize],
            player_keys: PLAYER_KEYS,
            fire_presses: [0; 3],
            last_fire: [false; 3],
            sandbox: Vec::new(),
            window_active: true,
            round_frozen: false,
            menu_open: false,
            capturing_key: false,
            captured_key: None,
        }
    }
}

impl Keyboard {
    fn set_key(&mut self, key: Key, down: bool) {
        let index = key as usize;
        let Some(blocked) = self.blocked.get_mut(index) else {
            return;
        };
        let menu_number =
            self.menu_open && matches!(key, Key::Key1 | Key::Key2 | Key::Key3 | Key::Key4);
        let shortcut = menu_number
            || matches!(
                key,
                Key::Escape
                    | Key::Enter
                    | Key::P
                    | Key::Tab
                    | Key::N
                    | Key::V
                    | Key::F
                    | Key::B
                    | Key::U
                    | Key::G
                    | Key::T
                    | Key::X
                    | Key::Z
                    | Key::R
            );
        if self.capturing_key {
            if down && !*blocked && self.window_active {
                if key == Key::Escape {
                    self.capturing_key = false;
                    self.captured_key = None;
                } else {
                    self.capturing_key = false;
                    self.captured_key = Some(key);
                }
                *blocked = true;
            } else if !down {
                *blocked = false;
            }
            return;
        }
        if *blocked || !self.window_active || (self.round_frozen && !shortcut) {
            *blocked = down;
            return;
        }
        let held = &mut self.held[index];
        if *held == down {
            return;
        }
        *held = down;
        if !down {
            return;
        }
        let p0_fire = self.player_keys[0][4];
        let p1_fire = self.player_keys[1][4];
        let p2_fire = self.player_keys[2][4];
        let p0_default_alias = p0_fire == Key::Space;
        if key == p0_fire {
            if !p0_default_alias || !self.held[Key::Q as usize] {
                self.queue_fire(0);
            }
        } else if p0_default_alias && key == Key::Q {
            if !self.held[Key::Space as usize] {
                self.queue_fire(0);
            }
        } else if key == p1_fire {
            self.queue_fire(1);
        } else if key == p2_fire {
            self.queue_fire(2);
        } else {
            {
                if !menu_number {
                    if let Some(action) = SandboxAction::from_key(key) {
                        self.sandbox.push(action);
                        return;
                    }
                }
                let presses = &mut self.pressed[key as usize];
                *presses = presses.saturating_add(1);
            }
        }
    }

    fn queue_fire(&mut self, player: usize) {
        self.fire_presses[player] = self.fire_presses[player].saturating_add(1);
    }

    pub fn take_press(&mut self, key: Key) -> bool {
        std::mem::take(&mut self.pressed[key as usize]) != 0
    }

    pub fn take_toggle(&mut self, key: Key) -> bool {
        std::mem::take(&mut self.pressed[key as usize]) % 2 == 1
    }

    pub fn reset(&mut self) {
        // Ignore auto-repeat from a key already down until its release arrives.
        for (blocked, held) in self.blocked.iter_mut().zip(&mut self.held) {
            *blocked |= std::mem::take(held);
        }
        self.pressed.fill(0);
        self.fire_presses.fill(0);
        self.last_fire.fill(false);
        self.sandbox.clear();
    }

    pub fn set_window_active(
        &mut self,
        active: bool,
        interrupted: bool,
        keys_down: impl FnOnce() -> Option<Vec<Key>>,
    ) {
        if interrupted || self.window_active != active {
            self.reset();
            self.window_active = active;
            // On Windows a key released in another window may never send us a key-up.
            if active {
                if let Some(keys) = keys_down() {
                    self.blocked.fill(false);
                    for key in keys {
                        self.blocked[key as usize] = true;
                    }
                }
            }
        }
    }

    pub fn set_round_frozen(&mut self, frozen: bool) {
        if self.round_frozen != frozen {
            self.reset();
            self.round_frozen = frozen;
        }
    }

    pub fn set_menu_open(&mut self, open: bool) {
        if self.menu_open != open {
            self.reset();
            self.menu_open = open;
        }
    }

    pub fn apply_sandbox(&mut self, battle: &mut Battle) -> bool {
        let (loadout, crate_spawned) = self.apply_sandbox_to(battle, 1);
        loadout || crate_spawned
    }

    pub fn apply_duel_sandbox(&mut self, battle: &mut Battle) -> (bool, bool) {
        self.apply_sandbox_to(battle, 2)
    }

    fn apply_sandbox_to(&mut self, battle: &mut Battle, players: usize) -> (bool, bool) {
        let mut loadout = false;
        let mut crate_spawned = false;
        for action in self.sandbox.drain(..) {
            match action {
                SandboxAction::Weapon(weapon) => {
                    for id in 0..players {
                        loadout |= battle.debug_set_weapon(id, weapon);
                    }
                }
                SandboxAction::Equipment(equipment) => {
                    loadout |= toggle_equipment(battle, players, equipment);
                }
                SandboxAction::Crate => crate_spawned |= battle.debug_spawn_crate(),
            }
        }
        (loadout, crate_spawned)
    }

    fn movement_axis(&mut self, first: Key, opposite: Key) -> (bool, bool) {
        let first_held = self.held[first as usize];
        let opposite_held = self.held[opposite as usize];
        let first_tap = self.take_press(first);
        let opposite_tap = self.take_press(opposite);
        (
            first_held || (first_tap && !opposite_held),
            opposite_held || (opposite_tap && !first_held),
        )
    }

    pub fn clear_sandbox(&mut self) {
        self.sandbox.clear();
    }

    
#[cfg(test)]
    pub fn next_tick(&mut self) -> [TankInput; 2] {
        std::array::from_fn(|player| self.player_tick(player))
    }

    pub fn next_tick_for(&mut self, count: usize) -> Vec<TankInput> {
        (0..count)
            .map(|player| {
                if player < PLAYER_KEYS.len() {
                    self.player_tick(player)
                } else {
                    TankInput::default()
                }
            })
            .collect()
    }

    pub fn player_keys(&self) -> &[[Key; 5]; 3] {
        &self.player_keys
    }

    pub fn set_player_key(&mut self, player: usize, action: usize, key: Key) {
        if player < 3 && action < 5 {
            self.player_keys[player][action] = key;
        }
    }

    pub fn reset_default_keys(&mut self) {
        self.player_keys = PLAYER_KEYS;
    }

    pub fn start_key_capture(&mut self) {
        self.capturing_key = true;
        self.captured_key = None;
    }

    pub fn cancel_key_capture(&mut self) {
        self.capturing_key = false;
        self.captured_key = None;
    }

    pub fn take_captured_key(&mut self) -> Option<Key> {
        self.captured_key.take()
    }

    pub fn player_profile_tick(&mut self, profile: usize) -> TankInput {
        if profile < 3 {
            self.player_tick(profile)
        } else {
            TankInput::default()
        }
    }

    fn player_tick(&mut self, player: usize) -> TankInput {
        if !self.window_active || self.round_frozen {
            return TankInput::default();
        }
        let [forward, backward, left, right, fire] = self.player_keys[player];
        let (forward, backward) = self.movement_axis(forward, backward);
        let (left, right) = self.movement_axis(left, right);
        let pending = &mut self.fire_presses[player];
        let alias_q = player == 0 && fire == Key::Space && self.held[Key::Q as usize];
        let held = self.held[fire as usize] || alias_q;
        let fire = if *pending == 0 {
            held
        } else if self.last_fire[player] {
            // The core needs a released tick to distinguish two short trigger pulls.
            false
        } else {
            *pending -= 1;
            true
        };
        self.last_fire[player] = fire;
        TankInput {
            forward,
            backward,
            left,
            right,
            fire,
        }
    }
}

fn toggle_equipment(battle: &mut Battle, players: usize, equipment: EquipmentKind) -> bool {
    let equip = battle.tanks()[..players]
        .iter()
        .any(|tank| tank.is_alive() && tank.equipment() != Some(equipment));
    let selected = equip.then_some(equipment);
    let mut changed = false;
    for id in 0..players {
        if selected == Some(EquipmentKind::ElToro)
            && battle.tanks()[id].weapon() != WeaponKind::Bullet
        {
            changed |= battle.debug_set_weapon(id, WeaponKind::Bullet);
        }
        changed |= battle.set_equipment(id, selected);
    }
    changed
}

pub struct KeyEvents(pub Rc<RefCell<Keyboard>>);

impl InputCallback for KeyEvents {
    fn add_char(&mut self, _: u32) {}

    fn set_key_state(&mut self, key: Key, down: bool) {
        self.0.borrow_mut().set_key(key, down);
    }
}


pub fn key_name(key: Key) -> &'static str {
    match key {
        Key::A => "A", Key::B => "B", Key::C => "C", Key::D => "D", Key::E => "E",
        Key::F => "F", Key::G => "G", Key::H => "H", Key::I => "I", Key::J => "J",
        Key::K => "K", Key::L => "L", Key::M => "M", Key::N => "N", Key::O => "O",
        Key::P => "P", Key::Q => "Q", Key::R => "R", Key::S => "S", Key::T => "T",
        Key::U => "U", Key::V => "V", Key::W => "W", Key::X => "X", Key::Y => "Y",
        Key::Z => "Z",
        Key::Key0 => "0", Key::Key1 => "1", Key::Key2 => "2", Key::Key3 => "3", Key::Key4 => "4",
        Key::Key5 => "5", Key::Key6 => "6", Key::Key7 => "7", Key::Key8 => "8", Key::Key9 => "9",
        Key::Space => "Space",
        Key::Enter => "Enter",
        Key::Up => "Up",
        Key::Down => "Down",
        Key::Left => "Left",
        Key::Right => "Right",
        Key::Tab => "Tab",
        Key::LeftShift => "LShift",
        Key::RightShift => "RShift",
        Key::LeftCtrl => "LCtrl",
        Key::RightCtrl => "RCtrl",
        Key::LeftAlt => "LAlt",
        Key::RightAlt => "RAlt",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Slash => "/",
        Key::Semicolon => ";",
        Key::Apostrophe => "'",
        Key::LeftBracket => "[",
        Key::RightBracket => "]",
        Key::Minus => "-",
        Key::Equal => "=",
        Key::Backspace => "Bksp",
        Key::NumPad0 => "Num0", Key::NumPad1 => "Num1", Key::NumPad2 => "Num2",
        Key::NumPad3 => "Num3", Key::NumPad4 => "Num4", Key::NumPad5 => "Num5",
        Key::NumPad6 => "Num6", Key::NumPad7 => "Num7", Key::NumPad8 => "Num8",
        Key::NumPad9 => "Num9",
        Key::F1 => "F1", Key::F2 => "F2", Key::F3 => "F3", Key::F4 => "F4",
        Key::F5 => "F5", Key::F6 => "F6", Key::F7 => "F7", Key::F8 => "F8",
        Key::F9 => "F9", Key::F10 => "F10", Key::F11 => "F11", Key::F12 => "F12",
        _ => "Key",
    }
}

/// 人类专属鼠标操控映射：严格将鼠标目标方向翻译为等价的 5 按键指令，
/// 依然受限于引擎原生 10°/tick 转向速度与前后移速，确保不破坏与五按键的公平性。
pub fn mouse_to_tank_input(
    pose: TankPose,
    target_world: Point,
    unit: f64,
    left_down: bool,
    right_down: bool,
) -> TankInput {
    let dx = target_world.x - pose.position.x;
    let dy = target_world.y - pose.position.y;
    let dist = dx.hypot(dy);
    // TankTrouble 坐标系：0° 朝正上 (-Y)，90° 朝正右 (+X)
    let desired_deg = dx.atan2(-dy).to_degrees();
    let mut delta = (desired_deg - pose.angle_deg) % 360.0;
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    let left = delta < -5.0;
    let right = delta > 5.0;
    let forward = !right_down && dist > 18.0 * unit && delta.abs() < 65.0;
    let backward = right_down;
    TankInput {
        forward,
        backward,
        left,
        right,
        fire: left_down,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap(input: &mut KeyEvents, key: Key) {
        input.set_key_state(key, true);
        input.set_key_state(key, false);
    }

    #[test]
    fn movement_and_fire_taps_delivered_in_one_window_update_reach_the_next_tick() {
        let keyboard = Rc::new(RefCell::new(Keyboard::default()));
        let mut events = KeyEvents(Rc::clone(&keyboard));
        for key in [Key::W, Key::A, Key::Q, Key::Down, Key::Right, Key::M] {
            tap(&mut events, key);
        }
        let mut keyboard = keyboard.borrow_mut();
        let [p1, p2] = keyboard.next_tick();
        assert!(p1.forward && p1.left && p1.fire);
        assert!(p2.backward && p2.right && p2.fire);
        assert_eq!(keyboard.next_tick(), [TankInput::default(); 2]);
    }

    #[test]
    fn distinct_trigger_pulls_get_separate_ticks_and_aliases_share_a_trigger() {
        let mut keyboard = Keyboard::default();
        for (key, down) in [
            (Key::Space, true),
            (Key::Space, true),
            (Key::Q, true),
            (Key::Space, false),
            (Key::Q, false),
            (Key::Q, true),
            (Key::Q, false),
        ] {
            keyboard.set_key(key, down);
        }
        assert_eq!(
            [(); 4].map(|_| keyboard.next_tick()[0].fire),
            [true, false, true, false]
        );

        keyboard.set_key(Key::S, true);
        keyboard.set_key(Key::Space, true);
        assert!([(); 3].into_iter().all(|_| {
            let input = keyboard.next_tick()[0];
            input.fire && input.backward
        }));
    }

    #[test]
    fn queued_taps_survive_render_polls_and_are_consumed_once_for_both_players() {
        let keyboard = Rc::new(RefCell::new(Keyboard::default()));
        let mut events = KeyEvents(Rc::clone(&keyboard));
        for key in [Key::W, Key::D, Key::Up, Key::Left] {
            events.set_key_state(key, true);
        }
        for fire in [Key::Q, Key::Space].into_iter().cycle().take(9) {
            tap(&mut events, fire);
            tap(&mut events, Key::M);
        }
        let mut keys = keyboard.borrow_mut();
        for frame in 0..20 {
            keys.set_window_active(true, false, || panic!("focus did not change"));
            keys.set_round_frozen(false);
            let [p1, p2] = keys.next_tick();
            assert!(p1.forward && p1.right && p2.forward && p2.left);
            assert_eq!([p1.fire, p2.fire], [frame < 18 && frame % 2 == 0; 2]);
        }
        drop(keys);
        for key in [Key::W, Key::D, Key::Up, Key::Left] {
            events.set_key_state(key, false);
        }
        assert_eq!(keyboard.borrow_mut().next_tick(), [TankInput::default(); 2]);
    }

    #[test]
    fn losing_focus_discards_queues_and_recovers_keys_released_in_another_window() {
        let keyboard = Rc::new(RefCell::new(Keyboard::default()));
        let mut events = KeyEvents(Rc::clone(&keyboard));
        let mut battle = Battle::new_random_round(2, Default::default(), None, 42).unwrap();
        for key in [Key::W, Key::Q, Key::N, Key::C] {
            events.set_key_state(key, true);
        }
        tap(&mut events, Key::M);
        assert!(keyboard.borrow_mut().next_tick()[0].fire);
        tap(&mut events, Key::M);
        keyboard
            .borrow_mut()
            .set_window_active(false, true, || None);
        for key in [Key::Q, Key::C, Key::R] {
            events.set_key_state(key, true);
        }
        tap(&mut events, Key::Up);
        keyboard
            .borrow_mut()
            .set_window_active(true, false, || Some(vec![Key::Q, Key::R]));
        for key in [Key::Q, Key::R] {
            events.set_key_state(key, true);
        }
        {
            let mut keys = keyboard.borrow_mut();
            assert!(!keys.take_press(Key::N));
            assert!(!keys.take_press(Key::R));
            assert!(!keys.apply_sandbox(&mut battle));
            assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
        }

        events.set_key_state(Key::Q, false);
        tap(&mut events, Key::Q);
        events.set_key_state(Key::W, true);
        let [p1, p2] = keyboard.borrow_mut().next_tick();
        assert!(p1.forward && p1.fire);
        assert_eq!(p2, TankInput::default());

        // A loss and regain between two polls must still invalidate the batch.
        tap(&mut events, Key::M);
        let mut keys = keyboard.borrow_mut();
        keys.set_window_active(true, true, || Some(vec![Key::W]));
        assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
    }

    #[test]
    fn restart_and_freeze_discard_gameplay_until_held_keys_are_released() {
        let mut keys = Keyboard::default();
        let mut battle = Battle::new_random_round(2, Default::default(), None, 42).unwrap();
        for restart in [Key::N, Key::R] {
            for key in [restart, Key::D, Key::Space, Key::Key2] {
                keys.set_key(key, true);
            }
            assert!(keys.take_press(restart));
            keys.reset();
            for key in [restart, Key::D, Key::Space, Key::Key2] {
                keys.set_key(key, true);
            }
            assert!(!keys.take_press(restart));
            assert!(!keys.apply_sandbox(&mut battle));
            assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
            for key in [restart, Key::D, Key::Space, Key::Key2] {
                keys.set_key(key, false);
            }
        }

        keys.set_key(Key::W, true);
        keys.set_key(Key::Space, true);
        keys.set_key(Key::C, true);
        keys.set_round_frozen(true);
        keys.set_key(Key::M, true);
        keys.set_key(Key::M, false);
        keys.set_key(Key::Left, true);
        keys.set_key(Key::R, true);
        assert!(keys.take_press(Key::R));
        assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
        keys.set_round_frozen(false);
        for key in [Key::W, Key::Space, Key::C, Key::Left] {
            keys.set_key(key, true);
        }
        assert!(!keys.apply_sandbox(&mut battle));
        assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
        keys.set_key(Key::Left, false);
        keys.set_key(Key::Left, true);
        assert!(keys.next_tick()[1].left);
    }

    #[test]
    fn reversing_to_held_movement_clears_the_opposite_tap() {
        let keyboard = Rc::new(RefCell::new(Keyboard::default()));
        let mut events = KeyEvents(Rc::clone(&keyboard));
        tap(&mut events, Key::W);
        tap(&mut events, Key::Right);
        events.set_key_state(Key::S, true);
        events.set_key_state(Key::Left, true);
        for _ in 0..2 {
            let [p1, p2] = keyboard.borrow_mut().next_tick();
            assert!(p1.backward && !p1.forward && p2.left && !p2.right);
        }
    }

    #[test]
    fn shortcuts_consume_down_edges_and_toggle_once_per_distinct_press() {
        let keyboard = Rc::new(RefCell::new(Keyboard::default()));
        let mut events = KeyEvents(Rc::clone(&keyboard));
        for key in [Key::P, Key::Tab, Key::N, Key::R] {
            events.set_key_state(key, true);
            assert!(keyboard.borrow_mut().take_press(key));
            events.set_key_state(key, true);
            assert!(!keyboard.borrow_mut().take_press(key));
            events.set_key_state(key, false);
        }
        for key in [Key::V, Key::F, Key::B, Key::U, Key::G, Key::T] {
            tap(&mut events, key);
            tap(&mut events, key);
            assert!(!keyboard.borrow_mut().take_toggle(key));
            events.set_key_state(key, true);
            events.set_key_state(key, true);
            assert!(keyboard.borrow_mut().take_toggle(key));
            events.set_key_state(key, true);
            assert!(!keyboard.borrow_mut().take_toggle(key));
        }
    }

    #[test]
    fn sandbox_commands_run_in_press_order_and_debounce_held_crate_key() {
        let keyboard = Rc::new(RefCell::new(Keyboard::default()));
        let mut events = KeyEvents(Rc::clone(&keyboard));
        let mut battle = Battle::new_random_round(2, Default::default(), None, 42).unwrap();
        for key in [Key::Key8, Key::Key2, Key::Key0, Key::Key9] {
            tap(&mut events, key);
        }
        events.set_key_state(Key::C, true);
        events.set_key_state(Key::C, true);
        assert!(keyboard.borrow_mut().apply_sandbox(&mut battle));
        assert_eq!(battle.tanks()[0].equipment(), Some(EquipmentKind::ElToro));
        assert_eq!(battle.snapshot().crates().len(), 1);
        assert!(!keyboard.borrow_mut().apply_sandbox(&mut battle));

        for key in [Key::Key8, Key::Key2] {
            tap(&mut events, key);
        }
        assert!(keyboard.borrow_mut().apply_sandbox(&mut battle));
        assert_eq!(battle.tanks()[0].weapon(), WeaponKind::Laser);
        assert_eq!(battle.tanks()[0].equipment(), None);
    }

    #[test]
    fn sandbox_keys_preserve_p1_only_and_can_reequip_both_duel_tanks() {
        let mut keyboard = Keyboard::default();
        let mut battle = Battle::new_random_round(2, Default::default(), None, 42).unwrap();
        let press = |keyboard: &mut Keyboard, key| {
            keyboard.set_key(key, true);
            keyboard.set_key(key, false);
        };
        press(&mut keyboard, Key::Key2);
        assert!(keyboard.apply_sandbox(&mut battle));
        assert_eq!(battle.tanks()[0].weapon(), WeaponKind::Laser);
        assert_eq!(battle.tanks()[1].weapon(), WeaponKind::Bullet);

        press(&mut keyboard, Key::Key8);
        assert_eq!(keyboard.apply_duel_sandbox(&mut battle), (true, false));
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Mine));
        press(&mut keyboard, Key::Key9);
        assert_eq!(keyboard.apply_duel_sandbox(&mut battle), (true, false));
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet
                && tank.equipment() == Some(EquipmentKind::ElToro)));
        press(&mut keyboard, Key::Key9);
        press(&mut keyboard, Key::Key0);
        press(&mut keyboard, Key::C);
        assert_eq!(keyboard.apply_duel_sandbox(&mut battle), (true, true));
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.equipment() == Some(EquipmentKind::Shield)));
    }

    #[test]
    fn menu_open_routes_mode_number_keys_to_presses_instead_of_sandbox() {
        let mut keyboard = Keyboard::default();
        keyboard.set_menu_open(true);
        keyboard.set_round_frozen(true);
        keyboard.set_key(Key::Key1, true);
        keyboard.set_key(Key::Key1, false);
        keyboard.set_key(Key::Key4, true);
        keyboard.set_key(Key::Key4, false);
        assert!(keyboard.take_press(Key::Key1));
        assert!(keyboard.take_press(Key::Key4));
        assert!(keyboard.sandbox.is_empty());

        keyboard.set_menu_open(false);
        keyboard.set_round_frozen(false);
        keyboard.set_key(Key::Key2, true);
        keyboard.set_key(Key::Key2, false);
        assert!(!keyboard.take_press(Key::Key2));
        assert_eq!(keyboard.sandbox.len(), 1);
    }

    #[test]
    fn mouse_mode_translates_heading_to_five_key_equivalent() {
        let pose = TankPose::new(Point::new(100.0, 100.0), 0.0); // facing UP (-Y)
        // Target straight ahead (UP): forward only, no turn
        let up = mouse_to_tank_input(pose, Point::new(100.0, 40.0), 1.0, true, false);
        assert!(up.forward && !up.left && !up.right && up.fire && !up.backward);
        // Target to the right (+X): turn right
        let right = mouse_to_tank_input(pose, Point::new(180.0, 100.0), 1.0, false, false);
        assert!(right.right && !right.left && !right.forward);
        // Right mouse button reverses
        let rev = mouse_to_tank_input(pose, Point::new(100.0, 40.0), 1.0, false, true);
        assert!(rev.backward && !rev.forward);
    }

    #[test]
    fn custom_keybinds_and_capture_work_for_any_keyboard_profile() {
        let mut kb = Keyboard::default();
        kb.start_key_capture();
        kb.set_key(Key::Y, true);
        kb.set_key(Key::Y, false);
        let captured = kb.take_captured_key();
        assert_eq!(captured, Some(Key::Y));

        kb.set_player_key(0, 0, Key::Y); // rebind P1 forward -> Y
        kb.set_player_key(0, 4, Key::H); // rebind P1 fire -> H
        kb.set_key(Key::Y, true);
        kb.set_key(Key::H, true);
        let inp = kb.player_profile_tick(0);
        assert!(inp.forward && inp.fire);
    }
}
