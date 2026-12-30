use crate::crossing::{self, Outcome};
use crate::flying_block::is_flying_block;
use crate::gun::is_player;
use crate::held::{self, holding};
use crate::hold::{is_dead_player, let_go, lose};
use gravity::rules::hold_point;
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

const PATIENCE: u32 = 100;

static TICKETS: OnceLock<TicketController> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {

    Leaving,

    Arrived,

    Sent,
}

#[derive(Clone, Copy, Debug)]
struct Trip {
    stage: Stage,
    ticks_left: u32,

    chunk: Option<ChunkRef>,
}

#[derive(Default)]
struct Trips(HashMap<u128, Trip>);

impl Trips {

    fn reach(&mut self, holder: u128, stage: Stage) -> &mut Trip {
        let chunk = self.0.get(&holder).and_then(|trip| trip.chunk);
        let trip = Trip {
            stage,
            ticks_left: PATIENCE,
            chunk,
        };
        let slot = self.0.entry(holder).or_insert(trip);
        *slot = trip;
        slot
    }

    fn stage(&self, holder: u128) -> Option<Stage> {
        self.0.get(&holder).map(|trip| trip.stage)
    }

    fn tick(&mut self) -> Vec<u128> {
        let mut late = Vec::new();
        for (&holder, trip) in &mut self.0 {
            trip.ticks_left = trip.ticks_left.saturating_sub(1);
            if trip.ticks_left > 0 {
                continue;
            }
            if trip.stage == Stage::Leaving {
                trip.stage = Stage::Arrived;
                trip.ticks_left = PATIENCE;
            } else {
                late.push(holder);
            }
        }
        late
    }
}

fn trips() -> MutexGuard<'static, Trips> {
    static TRIPS: OnceLock<Mutex<Trips>> = OnceLock::new();
    TRIPS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

pub fn register(r: &mut dyn Registrar, _ctx: &RegistrationContext) {
    let _ = TICKETS.set(r.register_ticket_controller("gravrust_gun:travel", false));
}

pub fn on_the_way(holder: u128) -> bool {
    trips().stage(holder).is_some()
}

fn end(host: &mut dyn ServerHost, holder: u128) {
    let trip = trips().0.remove(&holder);
    if let Some(chunk) = trip.and_then(|trip| trip.chunk) {
        hold_chunk(host, chunk, holder, false);
    }
}

fn hold_chunk(host: &mut dyn ServerHost, chunk: ChunkRef, holder: u128, held: bool) -> bool {
    TICKETS
        .get()
        .is_some_and(|&tickets| chunk.set_transient_forced(host, tickets, holder, held, false))
}

pub fn entity_travel_to_dimension(
    host: &mut dyn ServerHost,
    event: &mut EntityTravelToDimensionEvent<'_>,
) -> Flow {
    let traveller = event.entity;

    let is_player = host
        .living(traveller)
        .and_then(|living| living.player(&*host))
        .is_some();
    if event.cancelled || !is_player || stays_in_level(&*host, traveller, event.dimension) {
        return Flow::Continue;
    }
    if let Some(holder) = traveller.uuid(host)
        && holding().held_by(holder).is_some()
    {
        log::info!("{holder:x} leaves for {}", event.dimension);
        let holds_chunk = trips().reach(holder, Stage::Leaving).chunk.is_some();
        if !holds_chunk {
            stay_behind(host, holder, traveller);
        }
    }
    Flow::Continue
}

fn stay_behind(host: &mut dyn ServerHost, holder: u128, player: EntityRef) -> Option<()> {
    let level = player.level(&*host)?;
    let chunk = host.chunk(level, chunk_of(player.position(&*host)?))?;
    if hold_chunk(host, chunk, holder, true) {
        trips().reach(holder, Stage::Leaving).chunk = Some(chunk);
    } else {
        log::info!("the chunk {holder:x} leaves is not held loaded");
    }
    Some(())
}

fn chunk_of([x, _, z]: [f64; 3]) -> [i32; 2] {
    [x, z].map(|c| (c.floor() as i32).div_euclid(16))
}

fn stays_in_level(host: &dyn ServerHost, entity: EntityRef, dimension: &str) -> bool {
    entity
        .level(host)
        .and_then(|level| level.dimension().id(host))
        .is_some_and(|id| *id == *dimension)
}

pub fn player_changed_dimension(event: &PlayerChangedDimensionEvent<'_>) {
    let holder = event.player;
    let holds = holding().held_by(holder).is_some();
    if holds {
        log::info!("{holder:x} has arrived: what they hold is sent after them");
        trips().reach(holder, Stage::Arrived);
    }
}

pub fn together(host: &mut dyn ServerHost, holder: u128) {
    let stage = trips().stage(holder);

    if matches!(stage, Some(Stage::Arrived | Stage::Sent)) {
        crossing::cancel_waiting(holder, None);
    }
    if matches!(stage, Some(Stage::Arrived | Stage::Sent)) && !crossing::of_holder(holder) {
        log::info!("{holder:x} and what they hold are in the same level again");
        end(host, holder);
    }
}

pub fn follow(
    host: &mut dyn ServerHost,
    (holder, player, there): (u128, EntityRef, LevelRef),
    (entity, here): (EntityRef, LevelRef),
) {
    if is_dead_player(&*host, entity) || is_dead_player(&*host, player) {
        log::info!("what {holder:x} holds is let go: one of the two died on the way");
        let_go(host, holder);
        return;
    }

    let left = on_the_way(holder)
        || crossing::of_holder(holder)
        || holding().stayed_in(holder, here.dimension());
    if !left {
        log::info!("what {holder:x} held is let go: it was taken to another level");
        let_go(host, holder);
        return;
    }

    crossing::cancel_waiting(holder, Some(there.dimension()));
    let stage = trips().stage(holder);
    let sent =
        crossing::of_holder(holder) || (stage == Some(Stage::Sent) && is_player(&*host, entity));

    if sent || stage == Some(Stage::Leaving) {
        return;
    }

    let thing = holding().held_by(holder);
    if let Some(thing) = thing
        && is_flying_block(&*host, entity)
    {
        match crossing::start(host, holder, (thing, entity), there) {
            Ok(()) => {
                log::info!("the block {thing:x} held by {holder:x} is sent after them");
                trips().reach(holder, Stage::Sent);
            }
            Err(why) => {
                log::warn!("the block {thing:x} stays behind: {why}");
                lose(host, player);
            }
        }
        return;
    }
    if let Err(why) = send(host, player, there, entity) {
        log::info!("what {holder:x} holds stays behind: {why}");
        lose(host, player);
        return;
    }
    let still_here =
        thing.is_some_and(|thing| here.entity_by_uuid(&*host, EntityUuid(thing)).is_some());
    if !still_here {
        log::info!("what {holder:x} holds was sent after them");

        trips().reach(holder, Stage::Arrived);
    } else if is_player(&*host, entity) {
        log::info!("the player held by {holder:x} leaves after this tick");
        trips().reach(holder, Stage::Sent);
    } else {
        log::info!("what {holder:x} holds stays behind: its travel was cancelled");
        lose(host, player);
    }
}

pub fn level_tick(host: &mut dyn ServerHost, level: LevelRef) {
    let ended = crossing::level_tick(host, level, |host, level, holder| {
        let player = host.player(holder)?.entity();
        let there = player.level(&*host)?;
        (there.dimension() == level.dimension()).then_some(())?;
        Some(arrival(host, player, there))
    });
    for (holder, outcome) in ended {
        match outcome {
            Outcome::Done => {

                let stage = trips().stage(holder);
                if stage == Some(Stage::Sent) {
                    end(host, holder);
                }
            }
            Outcome::Again => {
                trips().reach(holder, Stage::Arrived);
            }
            Outcome::Failed(why) => {
                log::warn!("the block held by {holder:x} stays behind: {why}");
                end(host, holder);
                lose_by(host, holder);
            }
        }
    }
}

fn arrival(
    host: &mut dyn ServerHost,
    player: EntityRef,
    there: LevelRef,
) -> Result<[f64; 3], &'static str> {
    let (Some(eyes), Some([yaw, pitch])) = (player.eye_position(&*host), player.rotation(&*host))
    else {
        return Err("its holder has no place");
    };
    let point = hold_point(eyes, yaw.into(), pitch.into());

    if there.load_chunk(host, chunk_of(point)) {
        Ok(point)
    } else {
        Err("the chunk it would come to does not load")
    }
}

fn send(
    host: &mut dyn ServerHost,
    player: EntityRef,
    there: LevelRef,
    entity: EntityRef,
) -> Result<(), &'static str> {
    let point = arrival(host, player, there)?;
    let Some(dimension) = there.dimension().id(&*host) else {
        return Err("the level it would come to has no name");
    };
    entity.reset_fall_distance(host);
    if entity.teleport_to_level(host, &dimension, point, None) {
        Ok(())
    } else {
        Err("the engine does not move it to another level")
    }
}

fn lose_by(host: &mut dyn ServerHost, holder: u128) {
    let player = host.player(holder);
    match player {
        Some(player) => lose(host, player.entity()),
        None => {
            let_go(host, holder);
        }
    }
}

pub fn tick(host: &mut dyn ServerHost) {
    let late = trips().tick();
    for holder in late {
        log::info!("what {holder:x} holds is let go: it did not get to them in time");
        crossing::abort(holder);
        end(host, holder);
        lose_by(host, holder);
    }
    let on_the_way: Vec<u128> = trips().0.keys().copied().collect();
    for holder in on_the_way {
        let holds = holding().held_by(holder).is_some();

        if !holds && !crossing::of_holder(holder) {
            end(host, holder);
        }
    }
}

pub fn player_logged_out(host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
    let player = event.player;
    crossing::cancel_waiting(player, None);

    if !crossing::of_holder(player) {
        end(host, player);
    }
    holding().pulling.remove(&player);
    let_go(host, player);
}

pub fn server_stopping(host: &mut dyn ServerHost) {
    crossing::server_stopping(host);
    *trips() = Trips::default();
    held::server_stopped();
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANN: u128 = 1;

    #[test]
    fn an_arrival_that_is_not_told_counts_after_100_ticks() {
        let mut trips = Trips::default();
        trips.reach(ANN, Stage::Leaving);
        for _ in 1..PATIENCE {
            assert!(trips.tick().is_empty());
        }
        assert_eq!(trips.stage(ANN), Some(Stage::Leaving));
        assert!(trips.tick().is_empty());
        assert_eq!(trips.stage(ANN), Some(Stage::Arrived));
    }

    #[test]
    fn what_was_sent_has_100_ticks_to_get_there() {
        for stage in [Stage::Arrived, Stage::Sent] {
            let mut trips = Trips::default();
            trips.reach(ANN, stage);
            assert!((1..PATIENCE).all(|_| trips.tick().is_empty()));
            assert_eq!(trips.tick(), [ANN]);
        }
    }

    #[test]
    fn each_stage_starts_the_wait_again() {
        let mut trips = Trips::default();
        trips.reach(ANN, Stage::Leaving);
        trips.tick();
        assert_eq!(trips.reach(ANN, Stage::Arrived).ticks_left, PATIENCE);
        assert_eq!(trips.stage(ANN), Some(Stage::Arrived));
    }

    #[test]
    fn chunks_go_down_below_zero() {
        assert_eq!(chunk_of([-0.5, 64.0, 16.0]), [-1, 1]);
        assert_eq!(chunk_of([15.9, 64.0, -16.0]), [0, -1]);
    }
}
