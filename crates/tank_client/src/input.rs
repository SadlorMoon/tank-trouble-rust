//! Buffered 25 Hz keyboard input state machine ported from `2af1767`.
//!
//! Preserves rapid sub-tick taps across high-refresh render polls, deduplicates shared
//! trigger aliases (`Space` + `KeyQ`), inserts automatic release ticks between queued
//! short fire taps while keeping held triggers continuous (for Gatling / RC missile),
//! and safely drains/blocks stale keys across window blur, round freeze, and menu transitions.

use tank_core::{Battle, EquipmentKind, TankInput, WeaponKind};

/// Platform-independent physical key codes matching Web `KeyboardEvent.code`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum KeyCode {
    // Player 1: WASD + Space / Q
    KeyW = 0,
    KeyS,
    KeyA,
    KeyD,
    Space,
    KeyQ,
    // Player 2: Arrow keys + M
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    KeyM,
    // Player 3: IJKL + O
    KeyI,
    KeyK,
    KeyJ,
    KeyL,
    KeyO,
    // Digits 1..9, 0 (sandbox weapons/equipment or menu modes)
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Digit0,
    // Sandbox & UI shortcuts
    KeyC,
    Escape,
    Enter,
    KeyP,
    Tab,
    KeyN,
    KeyV,
    KeyF,
    F4,
    KeyB,
    KeyU,
    KeyG,
    KeyT,
    KeyR,
}

impl KeyCode {
    pub const COUNT: usize = Self::KeyR as usize + 1;

    /// Maps a standard W3C / DOM `KeyboardEvent.code` string to [`KeyCode`].
    pub fn from_dom_code(code: &str) -> Option<Self> {
        match code {
            "KeyW" => Some(Self::KeyW),
            "KeyS" => Some(Self::KeyS),
            "KeyA" => Some(Self::KeyA),
            "KeyD" => Some(Self::KeyD),
            "Space" => Some(Self::Space),
            "KeyQ" => Some(Self::KeyQ),
            "ArrowUp" => Some(Self::ArrowUp),
            "ArrowDown" => Some(Self::ArrowDown),
            "ArrowLeft" => Some(Self::ArrowLeft),
            "ArrowRight" => Some(Self::ArrowRight),
            "KeyM" => Some(Self::KeyM),
            "KeyI" => Some(Self::KeyI),
            "KeyK" => Some(Self::KeyK),
            "KeyJ" => Some(Self::KeyJ),
            "KeyL" => Some(Self::KeyL),
            "KeyO" => Some(Self::KeyO),
            "Digit1" | "Numpad1" => Some(Self::Digit1),
            "Digit2" | "Numpad2" => Some(Self::Digit2),
            "Digit3" | "Numpad3" => Some(Self::Digit3),
            "Digit4" | "Numpad4" => Some(Self::Digit4),
            "Digit5" | "Numpad5" => Some(Self::Digit5),
            "Digit6" | "Numpad6" => Some(Self::Digit6),
            "Digit7" | "Numpad7" => Some(Self::Digit7),
            "Digit8" | "Numpad8" => Some(Self::Digit8),
            "Digit9" | "Numpad9" => Some(Self::Digit9),
            "Digit0" | "Numpad0" => Some(Self::Digit0),
            "KeyC" => Some(Self::KeyC),
            "Escape" => Some(Self::Escape),
            "Enter" | "NumpadEnter" => Some(Self::Enter),
            "KeyP" => Some(Self::KeyP),
            "Tab" => Some(Self::Tab),
            "KeyN" => Some(Self::KeyN),
            "KeyV" => Some(Self::KeyV),
            "KeyF" => Some(Self::KeyF),
            "F4" => Some(Self::F4),
            "KeyB" => Some(Self::KeyB),
            "KeyU" => Some(Self::KeyU),
            "KeyG" => Some(Self::KeyG),
            "KeyT" => Some(Self::KeyT),
            "KeyR" => Some(Self::KeyR),
            _ => None,
        }
    }
}

pub const PLAYER_KEYS: [[KeyCode; 5]; 3] = [
    [
        KeyCode::KeyW,
        KeyCode::KeyS,
        KeyCode::KeyA,
        KeyCode::KeyD,
        KeyCode::Space,
    ],
    [
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::KeyM,
    ],
    [
        KeyCode::KeyI,
        KeyCode::KeyK,
        KeyCode::KeyJ,
        KeyCode::KeyL,
        KeyCode::KeyO,
    ],
];

const WEAPON_KEYS: [KeyCode; 8] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxAction {
    Weapon(WeaponKind),
    Equipment(EquipmentKind),
    Crate,
}

/// Actual calls in dispatch order. An unsuccessful crate attempt may still consume RNG.
pub(crate) enum SandboxCall {
    Weapon(usize, WeaponKind),
    Equipment(usize, Option<EquipmentKind>),
    Crate,
}

impl SandboxAction {
    fn from_key(key: KeyCode) -> Option<Self> {
        match key {
            KeyCode::Digit9 => Some(Self::Equipment(EquipmentKind::ElToro)),
            KeyCode::Digit0 => Some(Self::Equipment(EquipmentKind::Shield)),
            KeyCode::KeyC => Some(Self::Crate),
            _ => WEAPON_KEYS
                .iter()
                .position(|&weapon_key| weapon_key == key)
                .map(|index| Self::Weapon(SANDBOX_WEAPONS[index])),
        }
    }
}

pub type InputState = Keyboard;

#[derive(Clone, Debug)]
pub struct Keyboard {
    held: [bool; KeyCode::COUNT],
    blocked: [bool; KeyCode::COUNT],
    pressed: [usize; KeyCode::COUNT],
    fire_presses: [usize; 3],
    last_fire: [bool; 3],
    sandbox: Vec<SandboxAction>,
    window_active: bool,
    round_frozen: bool,
    menu_open: bool,
    p2_human_active: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Keyboard {
    pub fn new() -> Self {
        Self {
            held: [false; KeyCode::COUNT],
            blocked: [false; KeyCode::COUNT],
            pressed: [0; KeyCode::COUNT],
            fire_presses: [0; 3],
            last_fire: [false; 3],
            sandbox: Vec::new(),
            window_active: true,
            round_frozen: false,
            menu_open: false,
            p2_human_active: true,
        }
    }

    pub fn set_dom_key(&mut self, dom_code: &str, down: bool) -> bool {
        let Some(key) = KeyCode::from_dom_code(dom_code) else {
            return false;
        };
        self.set_key(key, down);
        true
    }

    pub fn set_key(&mut self, key: KeyCode, down: bool) {
        let index = key as usize;
        let Some(blocked) = self.blocked.get_mut(index) else {
            return;
        };
        let menu_number = self.menu_open
            && matches!(
                key,
                KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4
            );
        let menu_m = !self.p2_human_active && key == KeyCode::KeyM;
        let shortcut = menu_number
            || menu_m
            || matches!(
                key,
                KeyCode::Escape
                    | KeyCode::Enter
                    | KeyCode::KeyP
                    | KeyCode::Tab
                    | KeyCode::KeyN
                    | KeyCode::KeyV
                    | KeyCode::KeyF
                    | KeyCode::F4
                    | KeyCode::KeyB
                    | KeyCode::KeyU
                    | KeyCode::KeyG
                    | KeyCode::KeyT
                    | KeyCode::KeyR
            );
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
        match key {
            KeyCode::Space if !self.held[KeyCode::KeyQ as usize] => self.queue_fire(0),
            KeyCode::KeyQ if !self.held[KeyCode::Space as usize] => self.queue_fire(0),
            KeyCode::Space | KeyCode::KeyQ => {}
            KeyCode::KeyM if self.p2_human_active => self.queue_fire(1),
            KeyCode::KeyO => self.queue_fire(2),
            _ => {
                if !menu_number {
                    if let Some(action) = SandboxAction::from_key(key) {
                        self.sandbox.push(action);
                        return;
                    }
                }
                let presses = &mut self.pressed[index];
                *presses = presses.saturating_add(1);
            }
        }
    }

    fn queue_fire(&mut self, player: usize) {
        self.fire_presses[player] = self.fire_presses[player].saturating_add(1);
    }

    pub fn is_held(&self, key: KeyCode) -> bool {
        self.held[key as usize]
    }

    pub fn take_press(&mut self, key: KeyCode) -> bool {
        std::mem::take(&mut self.pressed[key as usize]) != 0
    }

    pub fn take_toggle(&mut self, key: KeyCode) -> bool {
        std::mem::take(&mut self.pressed[key as usize]) % 2 == 1
    }

    /// Clears all pending taps/queues and blocks any currently held keys until their release arrives.
    pub fn reset(&mut self) {
        for (blocked, held) in self.blocked.iter_mut().zip(&mut self.held) {
            *blocked |= std::mem::take(held);
        }
        self.pressed.fill(0);
        self.fire_presses.fill(0);
        self.last_fire.fill(false);
        self.sandbox.clear();
    }

    /// Convenience helper when the browser window/tab loses focus (`blur` / `visibilitychange`).
    /// Marks the window inactive until `set_window_active(true, ...)` or `ensure_window_active()`.
    pub fn clear_on_blur(&mut self) {
        self.set_window_active(false, true, || None);
    }

    /// Re-activates keyboard sampling after focus returns or when live DOM key events arrive.
    pub fn ensure_window_active(&mut self) {
        if !self.window_active {
            self.window_active = true;
            self.blocked.fill(false);
        }
    }

    pub fn set_window_active(
        &mut self,
        active: bool,
        interrupted: bool,
        keys_down: impl FnOnce() -> Option<Vec<KeyCode>>,
    ) {
        if interrupted || self.window_active != active {
            self.reset();
            self.window_active = active;
            // A key released while unfocused may never send a key-up event.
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

    pub fn set_p2_human_active(&mut self, active: bool) {
        self.p2_human_active = active;
    }

    pub fn apply_sandbox(&mut self, battle: &mut Battle) -> bool {
        let (loadout, crate_spawned) = self.apply_sandbox_to(battle, 1, |_| {});
        loadout || crate_spawned
    }

    pub fn apply_duel_sandbox(&mut self, battle: &mut Battle) -> (bool, bool) {
        self.apply_sandbox_to(battle, 2, |_| {})
    }

    pub(crate) fn apply_sandbox_to(
        &mut self, battle: &mut Battle, players: usize, mut record: impl FnMut(SandboxCall),
    ) -> (bool, bool) {
        let count = players.min(battle.tanks().len());
        let mut loadout = false;
        let mut crate_spawned = false;
        for action in self.sandbox.drain(..) {
            match action {
                SandboxAction::Weapon(weapon) => {
                    for id in 0..count {
                        if battle.debug_set_weapon(id, weapon) {
                            record(SandboxCall::Weapon(id, weapon));
                            loadout = true;
                        }
                    }
                }
                SandboxAction::Equipment(equipment) => {
                    loadout |= toggle_equipment(battle, count, equipment, &mut record);
                }
                SandboxAction::Crate => {
                    record(SandboxCall::Crate);
                    crate_spawned |= battle.debug_spawn_crate();
                }
            }
        }
        (loadout, crate_spawned)
    }

    fn movement_axis(&mut self, first: KeyCode, opposite: KeyCode) -> (bool, bool) {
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

    pub fn next_tick(&mut self) -> [TankInput; 2] {
        std::array::from_fn(|player| self.player_tick(player))
    }

    pub fn next_tick_3p(&mut self) -> [TankInput; 3] {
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

    pub fn player_tick(&mut self, player: usize) -> TankInput {
        if player >= PLAYER_KEYS.len() || !self.window_active || self.round_frozen {
            return TankInput::default();
        }
        let [forward, backward, left, right, fire] = PLAYER_KEYS[player];
        let (forward, backward) = self.movement_axis(forward, backward);
        let (left, right) = self.movement_axis(left, right);
        let pending = &mut self.fire_presses[player];
        let held = self.held[fire as usize] || (player == 0 && self.held[KeyCode::KeyQ as usize]);
        let fire = if *pending == 0 {
            held
        } else if self.last_fire[player] {
            // The 25 Hz core requires a released tick to distinguish two short trigger pulls.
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

fn toggle_equipment(
    battle: &mut Battle, players: usize, equipment: EquipmentKind, record: &mut impl FnMut(SandboxCall),
) -> bool {
    let equip = battle.tanks()[..players]
        .iter()
        .any(|tank| tank.is_alive() && tank.equipment() != Some(equipment));
    let selected = equip.then_some(equipment);
    let mut changed = false;
    for id in 0..players {
        if selected == Some(EquipmentKind::ElToro)
            && battle.tanks()[id].weapon() != WeaponKind::Bullet
        {
            if battle.debug_set_weapon(id, WeaponKind::Bullet) {
                changed = true;
                record(SandboxCall::Weapon(id, WeaponKind::Bullet));
            }
        }
        if battle.set_equipment(id, selected) {
            record(SandboxCall::Equipment(id, selected));
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap(keyboard: &mut Keyboard, key: KeyCode) {
        keyboard.set_key(key, true);
        keyboard.set_key(key, false);
    }

    #[test]
    fn movement_and_fire_taps_delivered_in_one_window_update_reach_the_next_tick() {
        let mut keyboard = Keyboard::default();
        for key in [
            KeyCode::KeyW,
            KeyCode::KeyA,
            KeyCode::KeyQ,
            KeyCode::ArrowDown,
            KeyCode::ArrowRight,
            KeyCode::KeyM,
        ] {
            tap(&mut keyboard, key);
        }
        let [p1, p2] = keyboard.next_tick();
        assert!(p1.forward && p1.left && p1.fire);
        assert!(p2.backward && p2.right && p2.fire);
        assert_eq!(keyboard.next_tick(), [TankInput::default(); 2]);
    }

    #[test]
    fn distinct_trigger_pulls_get_separate_ticks_and_aliases_share_a_trigger() {
        let mut keyboard = Keyboard::default();
        for (key, down) in [
            (KeyCode::Space, true),
            (KeyCode::Space, true),
            (KeyCode::KeyQ, true),
            (KeyCode::Space, false),
            (KeyCode::KeyQ, false),
            (KeyCode::KeyQ, true),
            (KeyCode::KeyQ, false),
        ] {
            keyboard.set_key(key, down);
        }
        assert_eq!(
            [(); 4].map(|_| keyboard.next_tick()[0].fire),
            [true, false, true, false]
        );

        keyboard.set_key(KeyCode::KeyS, true);
        keyboard.set_key(KeyCode::Space, true);
        assert!([(); 3].into_iter().all(|_| {
            let input = keyboard.next_tick()[0];
            input.fire && input.backward
        }));
    }

    #[test]
    fn nine_rapid_taps_in_one_sample_period_emit_eighteen_alternating_ticks_without_drops() {
        let mut keys = Keyboard::default();
        for key in [
            KeyCode::KeyW,
            KeyCode::KeyD,
            KeyCode::ArrowUp,
            KeyCode::ArrowLeft,
        ] {
            keys.set_key(key, true);
        }
        for fire in [KeyCode::KeyQ, KeyCode::Space].into_iter().cycle().take(9) {
            tap(&mut keys, fire);
            tap(&mut keys, KeyCode::KeyM);
        }
        for frame in 0..20 {
            keys.set_window_active(true, false, || panic!("focus did not change"));
            keys.set_round_frozen(false);
            let [p1, p2] = keys.next_tick();
            assert!(p1.forward && p1.right && p2.forward && p2.left);
            assert_eq!([p1.fire, p2.fire], [frame < 18 && frame % 2 == 0; 2]);
        }
        for key in [
            KeyCode::KeyW,
            KeyCode::KeyD,
            KeyCode::ArrowUp,
            KeyCode::ArrowLeft,
        ] {
            keys.set_key(key, false);
        }
        assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
    }

    #[test]
    fn losing_focus_discards_queues_and_recovers_keys_released_in_another_window() {
        let mut keyboard = Keyboard::default();
        let mut battle = Battle::new_random_round(2, Default::default(), None, 42).unwrap();
        for key in [KeyCode::KeyW, KeyCode::KeyQ, KeyCode::KeyN, KeyCode::KeyC] {
            keyboard.set_key(key, true);
        }
        tap(&mut keyboard, KeyCode::KeyM);
        assert!(keyboard.next_tick()[0].fire);
        tap(&mut keyboard, KeyCode::KeyM);
        keyboard.clear_on_blur();
        for key in [KeyCode::KeyQ, KeyCode::KeyC, KeyCode::KeyR] {
            keyboard.set_key(key, true);
        }
        tap(&mut keyboard, KeyCode::ArrowUp);
        keyboard.set_window_active(true, false, || Some(vec![KeyCode::KeyQ, KeyCode::KeyR]));
        for key in [KeyCode::KeyQ, KeyCode::KeyR] {
            keyboard.set_key(key, true);
        }
        assert!(!keyboard.take_press(KeyCode::KeyN));
        assert!(!keyboard.take_press(KeyCode::KeyR));
        assert!(!keyboard.apply_sandbox(&mut battle));
        assert_eq!(keyboard.next_tick(), [TankInput::default(); 2]);

        keyboard.set_key(KeyCode::KeyQ, false);
        tap(&mut keyboard, KeyCode::KeyQ);
        keyboard.set_key(KeyCode::KeyW, true);
        let [p1, p2] = keyboard.next_tick();
        assert!(p1.forward && p1.fire);
        assert_eq!(p2, TankInput::default());

        // A loss and regain between two polls must still invalidate the batch.
        tap(&mut keyboard, KeyCode::KeyM);
        keyboard.set_window_active(true, true, || Some(vec![KeyCode::KeyW]));
        assert_eq!(keyboard.next_tick(), [TankInput::default(); 2]);
    }

    #[test]
    fn restart_and_freeze_discard_gameplay_until_held_keys_are_released() {
        let mut keys = Keyboard::default();
        let mut battle = Battle::new_random_round(2, Default::default(), None, 42).unwrap();
        for restart in [KeyCode::KeyN, KeyCode::KeyR] {
            for key in [restart, KeyCode::KeyD, KeyCode::Space, KeyCode::Digit2] {
                keys.set_key(key, true);
            }
            assert!(keys.take_press(restart));
            keys.reset();
            for key in [restart, KeyCode::KeyD, KeyCode::Space, KeyCode::Digit2] {
                keys.set_key(key, true);
            }
            assert!(!keys.take_press(restart));
            assert!(!keys.apply_sandbox(&mut battle));
            assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
            for key in [restart, KeyCode::KeyD, KeyCode::Space, KeyCode::Digit2] {
                keys.set_key(key, false);
            }
        }

        keys.set_key(KeyCode::KeyW, true);
        keys.set_key(KeyCode::Space, true);
        keys.set_key(KeyCode::KeyC, true);
        keys.set_round_frozen(true);
        keys.set_key(KeyCode::KeyM, true);
        keys.set_key(KeyCode::KeyM, false);
        keys.set_key(KeyCode::ArrowLeft, true);
        keys.set_key(KeyCode::KeyR, true);
        assert!(keys.take_press(KeyCode::KeyR));
        assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
        keys.set_round_frozen(false);
        for key in [
            KeyCode::KeyW,
            KeyCode::Space,
            KeyCode::KeyC,
            KeyCode::ArrowLeft,
        ] {
            keys.set_key(key, true);
        }
        assert!(!keys.apply_sandbox(&mut battle));
        assert_eq!(keys.next_tick(), [TankInput::default(); 2]);
        keys.set_key(KeyCode::ArrowLeft, false);
        keys.set_key(KeyCode::ArrowLeft, true);
        assert!(keys.next_tick()[1].left);
    }

    #[test]
    fn reversing_to_held_movement_clears_the_opposite_tap() {
        let mut keyboard = Keyboard::default();
        tap(&mut keyboard, KeyCode::KeyW);
        tap(&mut keyboard, KeyCode::ArrowRight);
        keyboard.set_key(KeyCode::KeyS, true);
        keyboard.set_key(KeyCode::ArrowLeft, true);
        for _ in 0..2 {
            let [p1, p2] = keyboard.next_tick();
            assert!(p1.backward && !p1.forward && p2.left && !p2.right);
        }
    }

    #[test]
    fn shortcuts_consume_down_edges_and_toggle_once_per_distinct_press() {
        let mut keyboard = Keyboard::default();
        for key in [KeyCode::KeyP, KeyCode::Tab, KeyCode::KeyN, KeyCode::KeyR] {
            keyboard.set_key(key, true);
            assert!(keyboard.take_press(key));
            keyboard.set_key(key, true);
            assert!(!keyboard.take_press(key));
            keyboard.set_key(key, false);
        }
        for key in [
            KeyCode::KeyV,
            KeyCode::KeyF,
            KeyCode::KeyB,
            KeyCode::KeyU,
            KeyCode::KeyG,
            KeyCode::KeyT,
        ] {
            tap(&mut keyboard, key);
            tap(&mut keyboard, key);
            assert!(!keyboard.take_toggle(key));
            keyboard.set_key(key, true);
            keyboard.set_key(key, true);
            assert!(keyboard.take_toggle(key));
            keyboard.set_key(key, true);
            assert!(!keyboard.take_toggle(key));
        }
    }

    #[test]
    fn sandbox_commands_run_in_press_order_and_debounce_held_crate_key() {
        let mut keyboard = Keyboard::default();
        let mut battle = Battle::new_random_round(2, Default::default(), None, 42).unwrap();
        for key in [
            KeyCode::Digit8,
            KeyCode::Digit2,
            KeyCode::Digit0,
            KeyCode::Digit9,
        ] {
            tap(&mut keyboard, key);
        }
        keyboard.set_key(KeyCode::KeyC, true);
        keyboard.set_key(KeyCode::KeyC, true);
        assert!(keyboard.apply_sandbox(&mut battle));
        assert_eq!(battle.tanks()[0].equipment(), Some(EquipmentKind::ElToro));
        assert_eq!(battle.snapshot().crates().len(), 1);
        assert!(!keyboard.apply_sandbox(&mut battle));

        for key in [KeyCode::Digit8, KeyCode::Digit2] {
            tap(&mut keyboard, key);
        }
        assert!(keyboard.apply_sandbox(&mut battle));
        assert_eq!(battle.tanks()[0].weapon(), WeaponKind::Laser);
        assert_eq!(battle.tanks()[0].equipment(), None);
    }

    #[test]
    fn sandbox_keys_preserve_p1_only_and_can_reequip_both_duel_tanks_plus_dom_codes() {
        let mut keyboard = Keyboard::default();
        let mut battle = Battle::new_random_round(2, Default::default(), None, 42).unwrap();
        assert!(keyboard.set_dom_key("Digit2", true));
        assert!(keyboard.set_dom_key("Digit2", false));
        assert!(!keyboard.set_dom_key("UnrecognizedKey", true));
        assert!(keyboard.apply_sandbox(&mut battle));
        assert_eq!(battle.tanks()[0].weapon(), WeaponKind::Laser);
        assert_eq!(battle.tanks()[1].weapon(), WeaponKind::Bullet);

        tap(&mut keyboard, KeyCode::Digit8);
        assert_eq!(keyboard.apply_duel_sandbox(&mut battle), (true, false));
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Mine));
        tap(&mut keyboard, KeyCode::Digit9);
        assert_eq!(keyboard.apply_duel_sandbox(&mut battle), (true, false));
        assert!(battle
            .tanks()
            .iter()
            .all(|tank| tank.weapon() == WeaponKind::Bullet
                && tank.equipment() == Some(EquipmentKind::ElToro)));
        tap(&mut keyboard, KeyCode::Digit9);
        tap(&mut keyboard, KeyCode::Digit0);
        tap(&mut keyboard, KeyCode::KeyC);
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
        tap(&mut keyboard, KeyCode::Digit1);
        tap(&mut keyboard, KeyCode::Digit4);
        assert!(keyboard.take_press(KeyCode::Digit1));
        assert!(keyboard.take_press(KeyCode::Digit4));
        assert!(keyboard.sandbox.is_empty());

        keyboard.set_menu_open(false);
        keyboard.set_round_frozen(false);
        tap(&mut keyboard, KeyCode::Digit2);
        assert!(!keyboard.take_press(KeyCode::Digit2));
        assert_eq!(keyboard.sandbox.len(), 1);
    }
}
