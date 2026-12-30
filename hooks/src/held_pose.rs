use crate::held_gun::{is_gun, local_holds_gun};
use crate::settings::settings;
use mod_api::*;
use std::sync::{Mutex, MutexGuard, PoisonError};

const EQUIP: &str = "gravrust_gun:equip";
const EQUIP_VOLUME: f32 = 0.3;

const STEP: f32 = 0.4;

const LOWERED_BY: f32 = 0.6;

static RAISE: Mutex<Raise> = Mutex::new(Raise::new());

fn raise() -> MutexGuard<'static, Raise> {
    RAISE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
struct Raise {

    height: f32,

    lowering: bool,

    seen: Option<u8>,

    raised: Option<u8>,

    had_gun: bool,
}

impl Raise {
    const fn new() -> Self {
        Self {
            height: 1.0,
            lowering: false,
            seen: None,
            raised: None,
            had_gun: false,
        }
    }

    fn tick(&mut self, slot: u8, gun: bool, charge: f32) -> bool {
        let target = if std::mem::take(&mut self.lowering) {
            0.0
        } else {
            charge.powi(3)
        };
        self.height += (target - self.height).clamp(-STEP, STEP);

        let settled = self.seen.replace(slot) == Some(slot);
        if self.raised != Some(slot) {
            self.had_gun = false;
            if !settled || self.height < 1.0 {
                return false;
            }
            self.raised = Some(slot);
        }
        let had_gun = std::mem::replace(&mut self.had_gun, gun);
        gun && !had_gun
    }

    fn is_up(&self, slot: u8) -> bool {
        self.raised == Some(slot)
    }
}

pub fn get_arm_pose(host: &dyn ClientHost, event: &GetArmPoseEvent<'_>) -> Option<ArmPose> {
    if event.hand != Hand::Main || !is_gun(host, event.stack) {
        return None;
    }
    let entity = host.entity(event.entity_id)?;
    is_player(host, entity).then_some(ArmPose::Bow)
}

fn is_player(host: &dyn ClientHost, entity: EntityRef) -> bool {
    entity
        .kind(host)
        .is_some_and(|kind| kind.id(host) == "minecraft:player")
}

pub fn reequip(host: &dyn ClientHost, event: &mut ShouldCauseReequipAnimationInSlotEvent<'_>) {
    if event.slot != "mainhand" || !is_gun(host, event.stack) {
        return;
    }
    if !event.slot_changed {
        event.reequip = false;
    }
    raise().lowering = event.reequip;
}

pub fn render_hand(host: &dyn ClientHost, event: &mut RenderHandEvent<'_, '_>) -> Flow {
    let render = &mut *event.render;
    if render.hand == Hand::Main
        && render.stack.is_some_and(|stack| is_gun(host, stack))
        && host
            .local_selected_slot()
            .is_some_and(|slot| raise().is_up(slot))
    {
        render.translation[1] += LOWERED_BY * render.equip;
    }
    Flow::Continue
}

pub fn client_tick(host: &dyn ClientHost) {
    if host.is_paused() {
        return;
    }
    let Some(slot) = host.local_selected_slot() else {
        *raise() = Raise::new();
        return;
    };
    let charge = host.local_attack_strength_scale(1.0).unwrap_or(1.0);
    let due = raise().tick(slot, local_holds_gun(host), charge);
    if due && settings().client.equip_sound {
        host.play_local_sound(&equip_sound(), 0);
    }
}

fn equip_sound() -> SoundPlay {
    let mut play = SoundPlay::at(EQUIP, SoundSource::Players, [0.0; 3]);
    play.relative = true;
    play.volume = EQUIP_VOLUME;
    play
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks_to_sound(raise: &mut Raise, slot: u8, lowered: u8) -> Option<u8> {
        (0..20).find(|&tick| {
            raise.lowering = tick < lowered;
            let charge = (f32::from(tick) / 5.0).min(1.0);
            raise.tick(slot, true, charge)
        })
    }

    fn up_with(slot: u8, gun: bool) -> Raise {
        let mut raise = Raise::new();
        raise.tick(slot, gun, 1.0);
        raise.tick(slot, gun, 1.0);
        assert!(raise.is_up(slot));
        raise
    }

    #[test]
    fn a_chosen_gun_sounds_once_and_only_when_up() {
        let mut raise = up_with(0, false);
        let at = ticks_to_sound(&mut raise, 1, 3).expect("the sound is due");
        assert!(at > 3, "played at tick {at}, on the way");
        assert!(raise.is_up(1));
        assert!((0..40).all(|_| !raise.tick(1, true, 1.0)));
    }

    #[test]
    fn a_gun_in_another_slot_sounds_again() {
        let mut raise = up_with(1, true);
        assert!(ticks_to_sound(&mut raise, 2, 3).is_some());
        assert!(ticks_to_sound(&mut raise, 1, 3).is_some());
    }

    #[test]
    fn a_gun_appearing_in_the_chosen_slot_sounds_at_once() {
        let mut raise = up_with(1, false);
        assert!(raise.tick(1, true, 0.0));
        assert!(raise.is_up(1));

        assert!(!raise.tick(1, true, 0.0));
    }

    #[test]
    fn a_slot_left_before_the_hand_is_up_is_silent() {
        let mut raise = up_with(0, false);
        raise.lowering = true;
        assert!(!raise.tick(1, true, 0.0));
        assert!((0..20).all(|_| !raise.tick(0, false, 1.0)));
    }

    #[test]
    fn the_sound_is_soft_and_at_the_listener() {
        let play = equip_sound();
        assert_eq!((play.volume, play.pitch), (0.3, 1.0));
        assert!(play.relative);
    }
}
