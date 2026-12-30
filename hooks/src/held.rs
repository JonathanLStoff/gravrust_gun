use crate::flying_block;
use gravity::rules::{HOLD_DISTANCE, hold_point};
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

const BRING_PAUSE: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thrown {

    pub speed: f64,

    pub thrower: u128,
}

#[derive(Default)]
pub struct Sightings {
    seen: HashSet<u128>,

    missed: HashSet<u128>,
}

impl Sightings {

    pub fn see(&mut self, uuid: u128) -> bool {
        self.seen.insert(uuid)
    }

    pub fn end_tick(&mut self, listed: impl IntoIterator<Item = u128>) -> HashSet<u128> {
        let unseen: HashSet<u128> = listed
            .into_iter()
            .filter(|uuid| !self.seen.contains(uuid))
            .collect();
        let gone = unseen.intersection(&self.missed).copied().collect();
        self.missed = unseen;
        self.seen.clear();
        gone
    }
}

#[derive(Default)]
pub struct Holding {

    held: HashMap<u128, u128>,

    pub pulling: HashSet<u128>,

    pub thrown: HashMap<u128, Thrown>,

    pub creepers: HashMap<u128, bool>,

    pub pulling_in: HashMap<u128, DimensionKey>,

    pub held_seen: Sightings,
    pub thrown_seen: Sightings,
    pub pulling_seen: Sightings,

    together_in: HashMap<u128, DimensionKey>,

    brought: HashMap<u128, u32>,
}

impl Holding {

    pub fn set_held(&mut self, holder: u128, entity: Option<u128>) -> Option<u128> {
        let before = match entity {
            Some(entity) => {
                self.held
                    .retain(|&other, &mut thing| other == holder || thing != entity);
                self.thrown.remove(&entity);
                self.held.insert(holder, entity)
            }
            None => {
                self.together_in.remove(&holder);
                self.held.remove(&holder)
            }
        };
        before.filter(|&thing| Some(thing) != entity)
    }

    pub fn together(&mut self, holder: u128, level: DimensionKey) {
        self.together_in.insert(holder, level);
    }

    pub fn stayed_in(&self, holder: u128, here: DimensionKey) -> bool {
        self.together_in.get(&holder) == Some(&here)
    }

    pub fn may_bring(&self, holder: u128) -> bool {
        !self.brought.contains_key(&holder)
    }

    pub fn was_brought(&mut self, holder: u128) {
        self.brought.insert(holder, BRING_PAUSE);
    }

    pub fn held_by(&self, holder: u128) -> Option<u128> {
        self.held.get(&holder).copied()
    }

    pub fn pairs(&self) -> Vec<(u128, u128)> {
        self.held
            .iter()
            .map(|(&who, &thing)| (who, thing))
            .collect()
    }

    pub fn end_tick(&mut self) -> (Vec<(u128, u128)>, HashSet<u128>) {
        let flown = self.thrown_seen.end_tick(self.thrown.keys().copied());
        self.thrown.retain(|thing, _| !flown.contains(thing));

        self.creepers
            .retain(|thing, _| self.thrown.contains_key(thing));
        let idle = self.pulling_seen.end_tick(self.pulling.iter().copied());
        self.pulling.retain(|player| !idle.contains(player));
        self.pulling_in
            .retain(|player, _| self.pulling.contains(player));
        self.together_in
            .retain(|holder, _| self.held.contains_key(holder));
        self.brought.retain(|_, ticks| {
            *ticks -= 1;
            *ticks > 0
        });
        let pairs = self.pairs();
        let gone = self.held_seen.end_tick(self.held.values().copied());
        (pairs, gone)
    }

    pub fn holds_any(&self) -> bool {
        !self.held.is_empty()
    }

    pub fn is_held(&self, entity: u128) -> bool {
        self.held.values().any(|&thing| thing == entity)
    }
}

pub fn holding() -> MutexGuard<'static, Holding> {
    static HOLDING: OnceLock<Mutex<Holding>> = OnceLock::new();
    HOLDING
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

pub fn server_stopped() {
    *holding() = Holding::default();
}

const BLOCK_MIDDLE: f64 = 0.4625;

pub fn measured_position(host: &dyn ServerHost, entity: EntityRef) -> Option<[f64; 3]> {
    let kind = entity.kind(host)?.id(host);
    Some(measured_from(&kind, entity.position(host)?))
}

fn measured_from(kind: &str, [x, y, z]: [f64; 3]) -> [f64; 3] {
    if kind == flying_block::KIND {
        [x, y + BLOCK_MIDDLE, z]
    } else {
        [x, y, z]
    }
}

pub fn left_behind(position: [f64; 3], point: [f64; 3]) -> bool {
    let squared: f64 = (0..3).map(|i| (position[i] - point[i]).powi(2)).sum();
    squared > (3.0 * HOLD_DISTANCE).powi(2)
}

const BROUGHT_WITHIN: f64 = HOLD_DISTANCE - 0.25;

const UNDER_EYES: f64 = 0.3;

pub fn brought_to(eyes: [f64; 3], point: [f64; 3]) -> [f64; 3] {
    let from = [eyes[0], eyes[1] - UNDER_EYES, eyes[2]];
    let way: [f64; 3] = std::array::from_fn(|i| point[i] - from[i]);
    let length = way.iter().map(|w| w * w).sum::<f64>().sqrt();
    let part = (1.0 - BROUGHT_WITHIN / length).max(0.0);
    std::array::from_fn(|i| from[i] + way[i] * part)
}

pub fn comes_along(position: [f64; 3], point: [f64; 3], may_bring: bool, frozen: bool) -> bool {

    left_behind(position, point) || (too_far(position, point) && may_bring && !frozen)
}

pub fn too_far(position: [f64; 3], point: [f64; 3]) -> bool {
    let squared: f64 = (0..3).map(|i| (position[i] - point[i]).powi(2)).sum();
    squared > HOLD_DISTANCE * HOLD_DISTANCE
}

fn way_to(point: [f64; 3], position: [f64; 3], [low, high]: [[f64; 3]; 2]) -> [f64; 3] {
    [
        point[0] - position[0],
        point[1] - (low[1] + high[1]) / 2.0,
        point[2] - position[2],
    ]
}

pub fn move_to_hold_point(host: &mut dyn ServerHost, holder: EntityRef, entity: EntityRef) -> bool {
    let (Some(feet), Some(eyes), Some([yaw, pitch]), Some(measured)) = (
        holder.position(&*host),
        holder.eye_position(&*host),
        holder.rotation(&*host),
        measured_position(&*host, entity),
    ) else {
        return false;
    };
    let point = hold_point(eyes, yaw.into(), pitch.into());

    let is_block = flying_block::is_flying_block(&*host, entity);
    if too_far(measured, point) && !is_block && !entity.teleport_to(host, feet, None) {
        return false;
    }

    let (Some(position), Some(bounds)) = (entity.position(&*host), entity.bounding_box(&*host))
    else {
        return false;
    };

    if left_behind(position, point) {
        return false;
    }
    let velocity = way_to(point, position, bounds);

    let player = host.living(entity).and_then(|living| living.player(&*host));
    let moved = match player {
        Some(player) => player.set_velocity(host, velocity),
        None => entity.set_velocity(host, velocity),
    };
    entity.reset_fall_distance(host);
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANN: u128 = 1;
    const BOB: u128 = 2;
    const PIG: u128 = 10;
    const COW: u128 = 11;

    #[test]
    fn a_turn_leaves_nothing_behind_but_a_teleport_does() {
        let point = [0.0, 0.0, HOLD_DISTANCE];
        assert!(!left_behind([0.0, 0.0, -HOLD_DISTANCE], point));
        assert!(left_behind([4000.0, 0.0, 0.0], point));
    }

    #[test]
    fn holds_and_lets_go() {
        let mut holding = Holding::default();
        assert_eq!(holding.set_held(ANN, Some(PIG)), None);
        assert_eq!(holding.held_by(ANN), Some(PIG));
        assert!(holding.is_held(PIG));
        assert_eq!(holding.held_by(BOB), None);

        assert_eq!(holding.set_held(ANN, None), Some(PIG));
        assert_eq!(holding.held_by(ANN), None);
        assert!(!holding.is_held(PIG));
        assert_eq!(holding.set_held(ANN, None), None);
    }

    #[test]
    fn a_second_holder_takes_it_from_the_first() {
        let mut holding = Holding::default();
        holding.set_held(ANN, Some(PIG));
        assert_eq!(holding.set_held(BOB, Some(PIG)), None);
        assert_eq!(holding.held_by(ANN), None);
        assert_eq!(holding.held_by(BOB), Some(PIG));
    }

    #[test]
    fn holding_another_thing_lets_the_first_go() {
        let mut holding = Holding::default();
        holding.set_held(ANN, Some(PIG));
        assert_eq!(holding.set_held(ANN, Some(PIG)), None);
        assert_eq!(holding.set_held(ANN, Some(COW)), Some(PIG));
        assert!(!holding.is_held(PIG));
        assert!(holding.is_held(COW));
    }

    #[test]
    fn a_grab_takes_only_that_thing_off_the_thrown_list() {
        let mut holding = Holding::default();
        let thrown = Thrown {
            speed: 1.5,
            thrower: BOB,
        };
        holding.thrown.insert(PIG, thrown);
        holding.thrown.insert(COW, thrown);
        holding.set_held(ANN, Some(PIG));
        assert!(!holding.thrown.contains_key(&PIG));
        assert_eq!(holding.thrown.get(&COW), Some(&thrown));
    }

    #[test]
    fn one_is_gone_when_two_server_ticks_did_not_find_it() {
        let mut sightings = Sightings::default();
        assert!(sightings.end_tick([PIG, COW]).is_empty());
        sightings.see(PIG);
        assert_eq!(sightings.end_tick([PIG, COW]), HashSet::from([COW]));
        assert!(sightings.end_tick([PIG]).is_empty());
        assert_eq!(sightings.end_tick([PIG]), HashSet::from([PIG]));
    }

    #[test]
    fn a_second_level_does_not_find_it_anew() {
        let mut sightings = Sightings::default();
        assert!(sightings.see(PIG));
        assert!(!sightings.see(PIG));
        sightings.end_tick([PIG]);
        assert!(sightings.see(PIG));
    }

    #[test]
    fn what_no_level_finds_leaves_every_list() {
        let mut holding = Holding::default();
        let thrown = Thrown {
            speed: 1.5,
            thrower: BOB,
        };
        holding.thrown = HashMap::from([(PIG, thrown), (COW, thrown)]);
        holding.creepers = HashMap::from([(PIG, true), (COW, true)]);
        holding.pulling = HashSet::from([ANN, BOB]);
        holding.pulling_in = HashMap::from([
            (ANN, DimensionKey::OVERWORLD),
            (BOB, DimensionKey::OVERWORLD),
        ]);
        for _ in 0..3 {
            holding.thrown_seen.see(PIG);
            holding.pulling_seen.see(ANN);
            holding.end_tick();
        }
        assert_eq!(holding.thrown, HashMap::from([(PIG, thrown)]));
        assert_eq!(holding.creepers, HashMap::from([(PIG, true)]));
        assert_eq!(holding.pulling, HashSet::from([ANN]));
        assert!(!holding.pulling_in.contains_key(&BOB));
    }

    #[test]
    fn goes_the_whole_way_by_its_middle() {
        let bounds = [[-0.45, 64.0, -0.45], [0.45, 65.0, 0.45]];
        assert_eq!(
            way_to([3.0, 66.0, -1.0], [0.0, 64.0, 0.0], bounds),
            [3.0, 1.5, -1.0]
        );
    }

    #[test]
    fn a_flying_block_is_measured_from_its_middle() {
        let feet = [1.0, 64.0, -2.0];
        assert_eq!(
            measured_from("gravrust_gun:block", feet),
            [1.0, 64.4625, -2.0]
        );
        assert_eq!(measured_from("minecraft:pig", feet), feet);
    }

    #[test]
    fn a_block_is_brought_within_reach_whichever_way_its_holder_looks() {
        let eyes = [0.5, 65.62, 0.5];
        for pitch in [-90.0, -45.0, 0.0, 45.0, 90.0] {
            for yaw in [0.0, 90.0, 200.0] {
                let point = hold_point(eyes, yaw, pitch);
                let at = brought_to(eyes, point);
                assert!(!too_far(at, point), "{yaw} {pitch}");
                assert!((0..3).all(|i| (at[i] - eyes[i]).abs() < 0.6), "{at:?}");
            }
        }
    }

    #[test]
    fn a_block_stands_still_in_a_frozen_game() {

        let eyes = [0.5, 66.62, 4.5];
        let under = [0.5, 62.8, 4.8];
        let point = hold_point(eyes, 0.0, -20.0);
        assert!(comes_along(under, point, true, false));
        assert!(!comes_along(under, point, true, true));
        assert!(!comes_along(under, point, false, false));

        assert!(comes_along([0.5, 62.8, 40.0], point, false, true));

        assert!(!comes_along(point, point, true, false));
    }

    #[test]
    fn a_block_is_brought_at_most_once_in_a_while() {
        let mut holding = Holding::default();
        holding.set_held(ANN, Some(PIG));
        assert!(holding.may_bring(ANN));
        holding.was_brought(ANN);
        for _ in 0..BRING_PAUSE {
            assert!(!holding.may_bring(ANN));
            assert!(holding.may_bring(BOB));
            holding.end_tick();
        }
        assert!(holding.may_bring(ANN));
    }

    #[test]
    fn tells_a_holder_who_left_from_a_thing_that_was_taken_away() {
        let mut holding = Holding::default();
        holding.set_held(ANN, Some(PIG));
        assert!(!holding.stayed_in(ANN, DimensionKey::OVERWORLD));
        holding.together(ANN, DimensionKey::OVERWORLD);
        assert!(holding.stayed_in(ANN, DimensionKey::OVERWORLD));
        assert!(!holding.stayed_in(ANN, DimensionKey::NETHER));

        holding.set_held(ANN, Some(COW));
        assert!(holding.stayed_in(ANN, DimensionKey::OVERWORLD));
        holding.set_held(ANN, None);
        assert!(!holding.stayed_in(ANN, DimensionKey::OVERWORLD));
    }

    #[test]
    fn too_far_starts_past_the_hold_distance() {
        assert!(!too_far([0.0, 0.0, 3.5], [0.0; 3]));
        assert!(too_far([0.0, 0.0, 3.51], [0.0; 3]));
    }
}
