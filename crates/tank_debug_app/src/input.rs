use std::{cell::RefCell, rc::Rc};

use minifb::{InputCallback, Key};
use tank_core::{Battle, EquipmentKind, TankInput, WeaponKind};

const PLAYER_KEYS: [[Key; 5]; 2] = [
    [Key::W, Key::S, Key::A, Key::D, Key::Space],
    [Key::Up, Key::Down, Key::Left, Key::Right, Key::M],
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

pub struct Keyboard {
    held: [bool; Key::Count as usize],
    pressed: [bool; Key::Count as usize],
    fire_presses: [u8; 2],
    last_fire: [bool; 2],
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            held: [false; Key::Count as usize],
            pressed: [false; Key::Count as usize],
            fire_presses: [0; 2],
            last_fire: [false; 2],
        }
    }
}

impl Keyboard {
    fn set_key(&mut self, key: Key, down: bool) {
        let Some(held) = self.held.get_mut(key as usize) else {
            return;
        };
        if *held == down {
            return;
        }
        *held = down;
        if down {
            match key {
                Key::Space if !self.held[Key::Q as usize] => self.queue_fire(0),
                Key::Q if !self.held[Key::Space as usize] => self.queue_fire(0),
                Key::M => self.queue_fire(1),
                _ => self.pressed[key as usize] = true,
            }
        }
    }

    fn queue_fire(&mut self, player: usize) {
        self.fire_presses[player] = (self.fire_presses[player] + 1).min(4);
    }

    pub fn take_press(&mut self, key: Key) -> bool {
        std::mem::take(&mut self.pressed[key as usize])
    }

    pub fn clear_presses(&mut self) {
        self.pressed.fill(false);
        self.fire_presses.fill(0);
        self.last_fire.fill(false);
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
        for (key, weapon) in WEAPON_KEYS.into_iter().zip(SANDBOX_WEAPONS) {
            if self.take_press(key) {
                for id in 0..players {
                    loadout |= battle.debug_set_weapon(id, weapon);
                }
            }
        }
        for (key, equipment) in [
            (Key::Key9, EquipmentKind::ElToro),
            (Key::Key0, EquipmentKind::Shield),
        ] {
            if !self.take_press(key) {
                continue;
            }
            let equip = battle.tanks()[..players]
                .iter()
                .any(|tank| tank.is_alive() && tank.equipment() != Some(equipment));
            let selected = equip.then_some(equipment);
            for id in 0..players {
                if selected == Some(EquipmentKind::ElToro)
                    && battle.tanks()[id].weapon() != WeaponKind::Bullet
                {
                    loadout |= battle.debug_set_weapon(id, WeaponKind::Bullet);
                }
                loadout |= battle.set_equipment(id, selected);
            }
        }
        (
            loadout,
            self.take_press(Key::C) && battle.debug_spawn_crate(),
        )
    }

    pub fn next_tick(&mut self) -> [TankInput; 2] {
        std::array::from_fn(|player| {
            let [forward, backward, left, right, fire] = PLAYER_KEYS[player];
            let mut movement = |key: Key| self.take_press(key) | self.held[key as usize];
            let (forward, backward, left, right) = (
                movement(forward),
                movement(backward),
                movement(left),
                movement(right),
            );
            let pending = &mut self.fire_presses[player];
            let held = self.held[fire as usize] || (player == 0 && self.held[Key::Q as usize]);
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
        })
    }
}

pub struct KeyEvents(pub Rc<RefCell<Keyboard>>);

impl InputCallback for KeyEvents {
    fn add_char(&mut self, _: u32) {}

    fn set_key_state(&mut self, key: Key, down: bool) {
        self.0.borrow_mut().set_key(key, down);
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
}
