use mod_api::*;

pub const GRAVITY_GUN: &str = "gravrust_gun:gravity_gun";
pub const SUPERCHARGED: &str = "gravrust_gun:supercharged_gravity_gun";

const GREY: u32 = 0xFFAA_AAAA;

fn is_gun_id(id: &str) -> bool {
    id == GRAVITY_GUN || id == SUPERCHARGED
}

pub fn is_gun(host: &dyn Host, stack: &ItemStack) -> bool {
    is_gun_id(&stack.item().id(host))
}

pub fn local_holds_gun(host: &dyn ClientHost) -> bool {
    host.local_held_stack(Hand::Main)
        .is_some_and(|held| is_gun(host, &held))
}

fn acting_holds_gun(host: &dyn ServerHost) -> bool {
    host.acting_player()
        .and_then(|player| host.living(player.entity()))
        .and_then(|living| living.equipment(host, EquipmentSlot::MainHand))
        .is_some_and(|held| is_gun(host, &held))
}

fn side_holds_gun(host: HostSide) -> bool {
    match host {
        HostSide::Server(host) => acting_holds_gun(host),
        HostSide::Client(host) => local_holds_gun(host),
    }
}

fn without_clicks(input: ClickInput) -> ClickInput {
    ClickInput {
        attack_clicks: 0,
        use_clicks: 0,
        attack_down: false,
        use_down: false,
        ..input
    }
}

pub fn client_click_input(
    host: &dyn ClientHost,
    event: &ClientClickInputEvent,
) -> Option<ClickInput> {
    local_holds_gun(host).then(|| without_clicks(event.vanilla))
}

pub fn left_click_block(host: &dyn ServerHost, event: &mut LeftClickBlockEvent) -> Flow {
    event.cancelled |= acting_holds_gun(host);
    Flow::Continue
}

pub fn attack_entity(host: &dyn ServerHost, event: &mut AttackEntityEvent<'_>) -> Flow {
    event.cancelled |= acting_holds_gun(host);
    Flow::Continue
}

pub fn right_click_block(host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
    if side_holds_gun(host) {
        event.cancelled = true;
        *event.cancellation_result = InteractionResult::Fail;
    }
    Flow::Continue
}

pub fn right_click_item(host: HostSide, event: &mut RightClickItemEvent<'_>) -> Flow {
    if side_holds_gun(host) {
        event.cancelled = true;
        *event.cancellation_result = InteractionResult::Fail;
    }
    Flow::Continue
}

pub fn entity_interact(host: HostSide) -> Option<InteractionResult> {
    side_holds_gun(host).then_some(InteractionResult::Consume)
}

pub fn item_tooltip(host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
    if event.stack.item().id(host) == SUPERCHARGED {
        let at = event.lines.len().min(1);
        event
            .lines
            .insert(at, (Text::literal("Supercharged"), GREY));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tooltip_line_is_opaque_grey() {
        assert_eq!(GREY.to_be_bytes(), [0xFF, 0xAA, 0xAA, 0xAA]);
    }

    #[test]
    fn only_the_two_guns_are_guns() {
        assert!(is_gun_id(GRAVITY_GUN));
        assert!(is_gun_id(SUPERCHARGED));
        assert!(!is_gun_id("minecraft:stick"));
        assert!(!is_gun_id("other:gravrust_gun"));
        assert!(!is_gun_id("gravrust_gun:block"));
    }
}
