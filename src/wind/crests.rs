//! The wave trains the wind drives, which of them lead at a place, and how
//! their crests are bent to follow the local wind.

use bevy::{prelude::*, tasks::AsyncComputeTaskPool};

use super::{
    WIND_CELL, WIND_DIM, Wind,
    solver::{Level, solve},
};

const TRAINS: usize = 4;

const TRAIN_LENGTHS: [f32; TRAINS] = [0.36, 0.55, 0.85, 1.3];

const TRAIN_HEADINGS_DEGREES: [f32; TRAINS] = [5.0, -15.0, 15.0, -5.0];

const TRAIN_SPREAD: f32 = 0.7;

const LAND_WEIGHT: f32 = 0.02;

const WANDER_METRES: f32 = 1.2;

const WANDER_LENGTHS: [f32; 2] = [25.0, 70.0];

const WANDER_WAVES: usize = 12;

const WANDER_ENERGY: f32 = 0.7;

/// The plain waves a wind drives before the terrain bends them, one train per
/// lane.
pub struct WaveTrains {
    pub cycles_per_meter_x: Vec4,
    pub cycles_per_meter_z: Vec4,
    pub cycles_per_second: Vec4,
    pub speeds: Vec4,
}

impl WaveTrains {
    /// The waves of `wind` in a field baked for the prevailing `direction`.
    pub fn driven_by(wind: &Wind, direction: Vec2) -> Self {
        let lengths = Vec4::from_array(TRAIN_LENGTHS);
        let cycles_per_meter = (lengths * wind.wavelength).recip();
        let speeds = lengths.map(f32::sqrt) * wind.speed;
        let headings = TRAIN_HEADINGS_DEGREES
            .map(|degrees| Vec2::from_angle(degrees.to_radians()).rotate(direction));
        Self {
            cycles_per_meter_x: Vec4::from_array(headings.map(|h| h.x)) * cycles_per_meter,
            cycles_per_meter_z: Vec4::from_array(headings.map(|h| h.y)) * cycles_per_meter,
            cycles_per_second: speeds * cycles_per_meter,
            speeds,
        }
    }
}

/// The share of the pressure head each train has where waves are `length`
/// times the wind's wavelength, with trains of higher `favour` leading. The
/// squares of the shares add up to one.
pub fn train_shares(length: f32, favour: Vec4) -> [f32; TRAINS] {
    let length = length.clamp(TRAIN_LENGTHS[0], TRAIN_LENGTHS[TRAINS - 1]);
    let spacing = (TRAIN_LENGTHS[TRAINS - 1] / TRAIN_LENGTHS[0]).ln() / (TRAINS - 1) as f32;
    let energies: [f32; TRAINS] = std::array::from_fn(|i| {
        let apart = (length / TRAIN_LENGTHS[i]).ln() / spacing / TRAIN_SPREAD;
        (favour[i] - 0.5 * apart * apart).exp()
    });
    let total: f32 = energies.iter().sum();
    energies.map(|energy| (energy / total).sqrt())
}

/// How many metres off each cell the plain waves are looked up so that they
/// travel along `headings`.
pub fn shift_along(headings: &[Vec2], direction: Vec2, wet: &[f32]) -> Vec<Vec2> {
    let weight: Vec<f32> = wet.iter().map(|wet| wet.max(LAND_WEIGHT)).collect();
    let turned: Vec<Vec2> = headings.iter().map(|heading| heading - direction).collect();
    let across: Vec<Vec2> = turned.iter().map(|turned| turned.perp()).collect();
    let fits = AsyncComputeTaskPool::get().scope(|scope| {
        for wanted in [&turned, &across] {
            let weight = &weight;
            scope.spawn(async move { fit_gradient(wanted, weight) });
        }
    });
    fits[0]
        .iter()
        .zip(&fits[1])
        .map(|(along, across)| direction * *along + direction.perp() * *across)
        .collect()
}

fn fit_gradient(wanted: &[Vec2], weight: &[f32]) -> Vec<f32> {
    let system = Level::between(weight);
    let mut rhs = vec![0.0; WIND_DIM * WIND_DIM];
    for z in 0..WIND_DIM {
        for x in 0..WIND_DIM {
            let i = z * WIND_DIM + x;
            if x + 1 < WIND_DIM {
                let step = system.x[i] * (wanted[i].x + wanted[i + 1].x) * 0.5 * WIND_CELL;
                rhs[i] -= step;
                rhs[i + 1] += step;
            }
            if z + 1 < WIND_DIM {
                let step = system.z[i] * (wanted[i].y + wanted[i + WIND_DIM].y) * 0.5 * WIND_CELL;
                rhs[i] -= step;
                rhs[i + WIND_DIM] += step;
            }
        }
    }
    solve(system, &rhs)
}

/// Smooth made-up irregularity over the world: a shift in metres that bends
/// the crests, and how far each train is favoured.
pub struct Wander {
    pub shift: Vec<Vec2>,
    pub favours: Vec<Vec4>,
}

impl Wander {
    pub fn over_the_world() -> Self {
        let waves: Vec<(Vec2, [f32; 6])> = (0..WANDER_WAVES)
            .map(|n| {
                let part = |salt: usize| (((n * 7 + salt) as f32 + 0.5) * 0.618_034).fract();
                let length = WANDER_LENGTHS[0].lerp(WANDER_LENGTHS[1], part(0));
                let k = Vec2::from_angle(std::f32::consts::TAU * n as f32 * 0.618_034)
                    * std::f32::consts::TAU
                    / length;
                let phases = std::array::from_fn(|field| {
                    std::f32::consts::TAU
                        * ((n * n * 13 + field * (n * 5 + 3)) as f32 * 0.414_213_56).fract()
                });
                (k * WIND_CELL, phases)
            })
            .collect();
        let size = (2.0 / WANDER_WAVES as f32).sqrt();
        let rows = AsyncComputeTaskPool::get().scope(|scope| {
            for z in 0..WIND_DIM {
                let waves = &waves;
                scope.spawn(async move {
                    (0..WIND_DIM)
                        .map(|x| {
                            let at = Vec2::new(x as f32, z as f32);
                            waves.iter().fold([0.0; 6], |sums: [f32; 6], (k, phases)| {
                                let phase = k.dot(at);
                                std::array::from_fn(|i| sums[i] + size * (phase + phases[i]).sin())
                            })
                        })
                        .collect::<Vec<_>>()
                });
            }
        });
        let fields = rows.into_iter().flatten();
        let (shift, favours) = fields
            .map(|f| {
                (
                    Vec2::new(f[0], f[1]) * WANDER_METRES,
                    Vec4::new(f[2], f[3], f[4], f[5]) * WANDER_ENERGY,
                )
            })
            .unzip();
        Self { shift, favours }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wind::gradient;
    use bevy::tasks::TaskPool;

    #[test]
    fn train_shares_keep_the_energy_of_one_wave() {
        for length in [0.1, 0.36, 0.7, 1.3, 2.0] {
            for favour in [Vec4::ZERO, Vec4::new(1.0, -0.5, 0.7, -1.0)] {
                let energy: f32 = train_shares(length, favour).iter().map(|w| w * w).sum();
                assert!((energy - 1.0).abs() < 1e-5, "{length}: {energy}");
            }
        }
    }

    #[test]
    fn every_train_travels_at_its_own_angle_to_a_turning_wind() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let direction = Vec2::X;
        let headings: Vec<Vec2> = (0..WIND_DIM * WIND_DIM)
            .map(|i| Vec2::from_angle(0.6 * (i / WIND_DIM) as f32 / WIND_DIM as f32))
            .collect();
        let wet = vec![1.0; WIND_DIM * WIND_DIM];
        let shift = shift_along(&headings, direction, &wet);
        for degrees in TRAIN_HEADINGS_DEGREES {
            let turn = Vec2::from_angle(degrees.to_radians());
            let heading = turn.rotate(direction);
            let lead: Vec<f32> = shift.iter().map(|shift| shift.dot(heading)).collect();
            let along = |x, z| heading + gradient(&lead, x, z);
            let fitted = along(256, 256);
            let wanted = turn.rotate(headings[256 * WIND_DIM + 256]);
            assert!(
                fitted.angle_to(wanted).to_degrees().abs() < 6.0,
                "{degrees}: {fitted} {wanted}"
            );
        }
    }
}
