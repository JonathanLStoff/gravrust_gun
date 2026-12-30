use crate::crossing;
use crate::flying_block;
use crate::gun::{is_player, play_at};
use crate::held::{brought_to, comes_along, holding, measured_position, move_to_hold_point};
use crate::held_gun::is_gun;
use crate::logging::first_time;
use crate::pull;
use crate::spiders;
use crate::thrown;
use crate::travel;
use gravity::rules::{fireball_acceleration, hold_point};
use mod_api::*;

const ENDERMAN_ESCAPE: f64 = 6.0;

const PORTAL_COOLDOWN: i32 = 5;

const DROP_SOUND: &str = "gravrust_gun:drop";
const FALLING_BLOCK: &str = "minecraft:falling_block";
const FIREBALLS: [&str; 4] = [
    "minecraft:fireball",
    "minecraft:small_fireball",
    "minecraft:dragon_fireball",
    "minecraft:wither_skull",
];

#[derive(Clone, Copy, Debug)]
struct Grip {
    holder_alive: bool,
    gun_in_hand: bool,

    ridden: bool,

    dead_player: bool,

    enderman_off: Option<f64>,
}

impl Grip {
    fn holds(self) -> bool {
        self.holder_alive
            && self.gun_in_hand
            && !self.ridden
            && !self.dead_player
            && self.enderman_off.is_none_or(|off| off <= ENDERMAN_ESCAPE)
    }
}

pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef) {
    travel::level_tick(host, level);

    let pairs = holding().pairs();
    for (holder, thing) in pairs {

        let still = holding().held_by(holder) == Some(thing);
        if !still {
            continue;
        }

        let Some(entity) = level.entity_by_uuid(&*host, EntityUuid(thing)) else {
            continue;
        };
        holding().held_seen.see(thing);
        match find_holder(&*host, level, holder) {
            Some((there, who)) if there.dimension() == level.dimension() => {
                holding().together(holder, level.dimension());
                travel::together(host, holder);
                if !hold(host, who, entity) {
                    let_go(host, holder);
                }
            }
            Some((there, who)) => travel::follow(host, (holder, who, there), (entity, level)),
            None => {
                log::info!("{thing:x} let go: its holder {holder:x} is in no level");
                let_go(host, holder);
            }
        }
    }
    thrown::level_tick(host, level);
    pull::level_tick(host, level);
    spiders::level_tick(host, level);
}

fn find_holder(
    host: &dyn ServerHost,
    level: LevelRef,
    holder: u128,
) -> Option<(LevelRef, EntityRef)> {
    if let Some(player) = host.player(holder) {
        let player = player.entity();
        return Some((player.level(host)?, player));
    }
    let entity = level.entity_by_uuid(host, EntityUuid(holder))?;
    Some((level, entity))
}

pub fn server_tick(host: &mut dyn ServerHost, event: &ServerTickEvent<'_>) {
    if !matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
        return;
    }
    travel::tick(host);
    let (pairs, gone) = holding().end_tick();
    spiders::server_tick();
    for (holder, thing) in pairs {

        if gone.contains(&thing) && !travel::on_the_way(holder) {
            log::info!("{thing:x} let go: it is in no level that ticks");
            let_go(host, holder);
        }
    }
}

pub fn entity_tick_listened(event: &mut EntityTickListenedEvent) {
    event.listened |= holding().holds_any();
}

pub fn entity_tick_pre(host: &mut dyn ServerHost, event: &mut EntityTickPreEvent<'_>) -> Flow {
    if event.kind != FALLING_BLOCK {
        return Flow::Continue;
    }
    let Some(entity) = host.entity(event.entity) else {
        return Flow::Continue;
    };
    let held = entity
        .uuid(host)
        .is_some_and(|uuid| holding().is_held(uuid));
    if held {
        event.cancelled = true;
        if let Some(velocity) = entity.velocity(&*host) {
            entity.displace(host, velocity, MoveCause::SelfMovement);
        }
    }
    Flow::Continue
}

pub fn drop(host: &mut dyn ServerHost, holder: EntityRef, with_sound: bool) {
    let Some(uuid) = holder.uuid(host) else {
        return;
    };
    send_off_fireball(host, uuid);
    if with_sound {
        lose(host, holder);
    } else {
        let_go(host, uuid);
    }
}

pub fn lose(host: &mut dyn ServerHost, holder: EntityRef) {
    if let Some(uuid) = holder.uuid(host)
        && let_go(host, uuid)
        && let Some(level) = holder.level(&*host)
    {
        play_at(host, holder, level, DROP_SOUND);
    }
}

fn send_off_fireball(host: &mut dyn ServerHost, holder: u128) {
    let held = holding().held_by(holder);

    if let Some((_, entity)) = held.and_then(|thing| find(&*host, thing))
        && is_one_of(&*host, entity, &FIREBALLS)
        && let Some(velocity) = entity.velocity(&*host)
    {
        entity.push(host, fireball_acceleration(velocity));
    }
}

pub fn let_go(host: &mut dyn ServerHost, holder: u128) -> bool {
    let thing = holding().set_held(holder, None);
    let Some(thing) = thing else {
        return false;
    };

    if let Some((_, entity)) = find(&*host, thing) {
        entity.set_portal_cooldown(host, 0);
    }
    true
}

pub fn find(host: &dyn ServerHost, uuid: u128) -> Option<(LevelRef, EntityRef)> {
    host.levels().list_levels().into_iter().find_map(|level| {
        let entity = level.entity_by_uuid(host, EntityUuid(uuid))?;
        Some((level, entity))
    })
}

pub fn is_one_of(host: &dyn ServerHost, entity: EntityRef, kinds: &[&str]) -> bool {
    entity
        .kind(host)
        .is_some_and(|kind| kinds.contains(&&*kind.id(host)))
}

fn hold(host: &mut dyn ServerHost, holder: EntityRef, entity: EntityRef) -> bool {
    let grip = grip(&*host, holder, entity);
    if !grip.holds() {
        log::info!("let go: {grip:?}");
        return false;
    }
    let entity = brought_along(host, holder, entity).unwrap_or(entity);

    move_to_hold_point(host, holder, entity);
    entity.set_portal_cooldown(host, PORTAL_COOLDOWN);
    true
}

fn brought_along(
    host: &mut dyn ServerHost,
    holder: EntityRef,
    entity: EntityRef,
) -> Option<EntityRef> {
    if !flying_block::is_flying_block(&*host, entity) {
        return None;
    }
    let [yaw, pitch] = holder.rotation(&*host)?;
    let eyes = holder.eye_position(&*host)?;
    let point = hold_point(eyes, yaw.into(), pitch.into());
    let (who, old) = (holder.uuid(host)?, entity.uuid(host)?);
    let at = measured_position(&*host, entity)?;

    let may_bring = holding().may_bring(who);
    let frozen = host.tick_rate_is_frozen() == Some(true);

    if !comes_along(at, point, may_bring, frozen) || crossing::involves(old) {
        return None;
    }
    let level = entity.level(&*host)?;
    let brought = flying_block::bring(host, level, entity, brought_to(eyes, point));
    let new = brought.and_then(|brought| brought.uuid(host));
    let Some(new) = new else {
        if first_time("not brought", old) {
            log::warn!("the block {old:x} held by {who:x} could not be brought to them");
        }
        return None;
    };
    log::debug!("the block {old:x} held by {who:x} was brought to them as {new:x}");
    let mut holding = holding();
    holding.set_held(who, Some(new));
    holding.was_brought(who);
    brought
}

pub fn is_dead_player(host: &dyn ServerHost, entity: EntityRef) -> bool {
    is_player(host, entity) && entity.is_alive(host) != Some(true)
}

fn grip(host: &dyn ServerHost, holder: EntityRef, entity: EntityRef) -> Grip {
    let gun_in_hand = host
        .living(holder)
        .and_then(|living| living.equipment(host, EquipmentSlot::MainHand))
        .is_some_and(|stack| is_gun(host, &stack));
    let enderman_off = is_one_of(host, entity, &["minecraft:enderman"])
        .then(|| off_hold_point(host, holder, entity))
        .flatten();
    Grip {
        holder_alive: holder.is_alive(host) == Some(true),
        gun_in_hand,
        ridden: holder.vehicle(host) == Some(entity),
        dead_player: is_dead_player(host, entity),
        enderman_off,
    }
}

fn off_hold_point(host: &dyn ServerHost, holder: EntityRef, entity: EntityRef) -> Option<f64> {
    let [yaw, pitch] = holder.rotation(host)?;
    let point = hold_point(holder.eye_position(host)?, yaw.into(), pitch.into());
    Some(distance(entity.position(host)?, point))
}

pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: Grip = Grip {
        holder_alive: true,
        gun_in_hand: true,
        ridden: false,
        dead_player: false,
        enderman_off: None,
    };

    #[test]
    fn holds_while_nothing_is_wrong() {
        assert!(HELD.holds());
    }

    #[test]
    fn lets_go_for_each_reason_alone() {
        let reasons = [
            Grip {
                holder_alive: false,
                ..HELD
            },
            Grip {
                gun_in_hand: false,
                ..HELD
            },
            Grip {
                ridden: true,
                ..HELD
            },
            Grip {
                dead_player: true,
                ..HELD
            },
        ];
        for grip in reasons {
            assert!(!grip.holds(), "{grip:?}");
        }
    }

    #[test]
    fn an_enderman_gets_away_past_six_blocks() {
        let off = |off| Grip {
            enderman_off: Some(off),
            ..HELD
        };
        assert!(off(3.6).holds());
        assert!(off(6.0).holds());
        assert!(!off(6.01).holds());
    }

    #[test]
    fn distance_is_straight() {
        assert_eq!(distance([1.0, 2.0, 3.0], [1.0, 5.0, 7.0]), 5.0);
    }
}
