pub const HOLD_DISTANCE: f64 = 3.5;

pub const LAUNCH_POWER: f64 = 10.0;

pub const SUPERCHARGED_LAUNCH_POWER: f64 = 12.0;

pub const MIN_LAUNCH_DISTANCE: f64 = 3.0;

pub const LAUNCH_FUEL_FACTOR: i32 = 3;

pub const DEFAULT_FUEL_AMOUNT: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuelSettings {

    pub enabled: bool,

    pub custom: bool,

    pub custom_amount: i32,
}

impl Default for FuelSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            custom: false,
            custom_amount: 1,
        }
    }
}

pub fn hold_point(eyes: [f64; 3], yaw: f64, pitch: f64) -> [f64; 3] {
    let (yaw_sin, yaw_cos) = yaw.to_radians().sin_cos();
    let (pitch_sin, pitch_cos) = pitch.to_radians().sin_cos();
    [
        eyes[0] - HOLD_DISTANCE * yaw_sin * pitch_cos,
        eyes[1] - HOLD_DISTANCE * pitch_sin,
        eyes[2] + HOLD_DISTANCE * yaw_cos * pitch_cos,
    ]
}

pub fn launch_velocity(
    holder: [f64; 3],
    eyes: [f64; 3],
    target: [f64; 3],
    target_middle: [f64; 3],
    supercharged: bool,
) -> [f64; 3] {
    let power = if supercharged {
        SUPERCHARGED_LAUNCH_POWER
    } else {
        LAUNCH_POWER
    };
    let [dx, dy, dz] = [0, 1, 2].map(|axis| target[axis] - holder[axis]);
    let distance = (dx * dx + dy * dy + dz * dz)
        .sqrt()
        .max(MIN_LAUNCH_DISTANCE);
    let sideways = 0.3 * power / distance;
    [
        dx * sideways,
        (target_middle[1] - eyes[1]) * 0.52,
        dz * sideways,
    ]
}

pub fn fireball_acceleration(velocity: [f64; 3]) -> [f64; 3] {
    [
        velocity[0] / 8.0,
        velocity[1] / 8.0 - 0.03,
        velocity[2] / 8.0,
    ]
}

pub fn block_allowed(hardness: f32, listed: bool, whitelist: bool, forbidden: bool) -> bool {
    hardness >= 0.0 && !forbidden && listed == whitelist
}

pub fn fuel_plan(counts: &[i32], amount: i32) -> Option<Vec<i32>> {
    let mut missing = amount.max(0);
    let plan = counts
        .iter()
        .map(|&count| {
            let taken = count.max(0).min(missing);
            missing -= taken;
            taken
        })
        .collect();
    (missing == 0).then_some(plan)
}

pub fn fuel_cost(
    settings: &FuelSettings,
    creative: bool,
    keep_inventory: bool,
    launch: bool,
) -> i32 {
    if !settings.enabled || creative || keep_inventory {
        return 0;
    }
    let amount = if settings.custom {
        settings.custom_amount.max(0)
    } else {
        DEFAULT_FUEL_AMOUNT
    };
    if launch {
        amount.saturating_mul(LAUNCH_FUEL_FACTOR)
    } else {
        amount
    }
}
