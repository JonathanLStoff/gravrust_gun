use crate::held::{Sightings, holding};
use crate::hold::is_one_of;
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

const SPIDERS: [&str; 2] = ["minecraft:spider", "minecraft:cave_spider"];
const SECONDS_A_DAY: u64 = 86_400;

#[derive(Default)]
struct Spinning {

    christmas: bool,

    spiders: HashMap<u128, bool>,
    seen: Sightings,
}

fn spinning() -> MutexGuard<'static, Spinning> {
    static SPINNING: OnceLock<Mutex<Spinning>> = OnceLock::new();
    SPINNING
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

pub fn server_started() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    *spinning() = Spinning {
        christmas: is_christmas(now),
        ..Spinning::default()
    };
}

pub fn server_stopped() {
    *spinning() = Spinning::default();
}

fn is_christmas(seconds: u64) -> bool {
    let mut day = seconds / SECONDS_A_DAY;
    let mut year = 1970;
    while day >= days_in(year) {
        day -= days_in(year);
        year += 1;
    }

    days_in(year) - day == 7
}

fn days_in(year: u64) -> u64 {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    if leap { 366 } else { 365 }
}

fn angle(time: i64) -> f32 {
    time.rem_euclid(5) as f32 * 72.0
}

fn spins(on_ground: bool, held: bool) -> bool {
    !on_ground && !held
}

impl Spinning {

    fn end_tick(&mut self) {
        let gone = self.seen.end_tick(self.spiders.keys().copied());
        self.spiders.retain(|spider, _| !gone.contains(spider));
    }
}

pub fn server_tick() {
    spinning().end_tick();
}

pub fn level_tick(host: &mut dyn ServerHost, level: LevelRef) {
    if !spinning().christmas {
        return;
    }
    remember_held(&*host, level);

    let list: Vec<(u128, bool)> = spinning().spiders.iter().map(|(&k, &v)| (k, v)).collect();
    for (spider, turned) in list {

        let Some(entity) = level.entity_by_uuid(&*host, EntityUuid(spider)) else {
            continue;
        };
        spinning().seen.see(spider);
        let turned = turn(host, level, spider, entity, turned);
        let mut spinning = spinning();
        match turned {
            Some(turned) => spinning.spiders.insert(spider, turned),
            None => spinning.spiders.remove(&spider),
        };
    }
}

fn remember_held(host: &dyn ServerHost, level: LevelRef) {
    let pairs = holding().pairs();
    for (_, thing) in pairs {
        let known = spinning().spiders.contains_key(&thing);
        if !known
            && level
                .entity_by_uuid(host, EntityUuid(thing))
                .is_some_and(|entity| is_one_of(host, entity, &SPIDERS))
        {
            spinning().spiders.insert(thing, false);
        }
    }
}

fn turn(
    host: &mut dyn ServerHost,
    level: LevelRef,
    spider: u128,
    entity: EntityRef,
    turned: bool,
) -> Option<bool> {
    if entity.is_alive(&*host) != Some(true) {
        return None;
    }
    let held = holding().is_held(spider);
    let spin = spins(entity.on_ground(&*host) != Some(false), held);
    if !spin && !turned {
        return Some(false);
    }
    let [yaw, pitch] = entity.rotation(&*host)?;

    let (yaw, head) = if spin {
        let angle = angle(level.game_time(&*host)?);
        (angle, angle)
    } else {
        (yaw, entity.head_yaw(&*host)?)
    };
    for player in level.online_players(&*host)? {

        entity.set_rotation_for(host, player, yaw, pitch, head);
    }
    Some(spin)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHRISTMAS_2023: u64 = 1_703_462_400;
    const CHRISTMAS_2024: u64 = 1_735_084_800;

    #[test]
    fn forgets_only_spiders_that_no_level_finds() {
        let mut spinning = Spinning {
            spiders: HashMap::from([(1, true), (2, false)]),
            ..Spinning::default()
        };
        for _ in 0..3 {
            spinning.seen.see(1);
            spinning.end_tick();
        }
        assert_eq!(spinning.spiders, HashMap::from([(1, true)]));
    }

    #[test]
    fn only_25_december_is_christmas() {

        for start in [CHRISTMAS_2023, CHRISTMAS_2024] {
            assert!(!is_christmas(start - SECONDS_A_DAY), "24 December");
            assert!(!is_christmas(start - 1), "the end of 24 December");
            assert!(is_christmas(start), "the start of 25 December");
            assert!(is_christmas(start + SECONDS_A_DAY - 1), "its end");
            assert!(!is_christmas(start + SECONDS_A_DAY), "26 December");
        }
    }

    #[test]
    fn christmas_comes_once_a_year() {

        let first = CHRISTMAS_2023 - 358 * SECONDS_A_DAY;
        let days = (0..365 * 4 + 1).filter(|day| is_christmas(first + day * SECONDS_A_DAY));
        assert_eq!(days.count(), 4);
    }

    #[test]
    fn turns_around_in_five_ticks() {
        let angles: Vec<f32> = (0..6).map(angle).collect();
        assert_eq!(angles, [0.0, 72.0, 144.0, 216.0, 288.0, 0.0]);
    }

    #[test]
    fn spins_only_in_the_air_and_let_go() {
        assert!(spins(false, false));
        assert!(!spins(true, false));
        assert!(!spins(false, true));
        assert!(!spins(true, true));
    }
}
