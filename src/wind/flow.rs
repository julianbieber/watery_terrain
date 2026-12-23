//! The direction and speed the terrain gives the prevailing wind at each place.

use bevy::{prelude::*, tasks::AsyncComputeTaskPool};

use super::{
    WIND_CELL, WIND_DIM, gradient,
    ground::Ground,
    solver::{Level, solve},
};

const LAYER_CLEARANCE: f32 = 10.0;

const HILL_SMOOTHING: f32 = 5.0;

const STEERING: f32 = 3.0;

const MAX_TURN: f32 = std::f32::consts::FRAC_PI_3;

/// The local wind: where it blows, as unit vectors, and its speed relative to
/// the median over the water.
pub struct Flow {
    pub headings: Vec<Vec2>,
    pub speeds: Vec<f32>,
}

impl Flow {
    pub fn over(ground: &Ground, direction: Vec2) -> Self {
        let velocity = terrain_flow(&ground.surface, direction);
        let usual = median_over_water(&velocity, &ground.wet);
        Self {
            headings: velocity
                .iter()
                .map(|v| {
                    let turn = direction.angle_to(*v) * STEERING;
                    Vec2::from_angle(turn.clamp(-MAX_TURN, MAX_TURN)).rotate(direction)
                })
                .collect(),
            speeds: velocity.iter().map(|v| v.length() / usual).collect(),
        }
    }
}

fn terrain_flow(surface: &[f32], direction: Vec2) -> Vec<Vec2> {
    let flows = AsyncComputeTaskPool::get().scope(|scope| {
        scope.spawn(async move { hill_flow(surface, direction) });
        scope.spawn(async move { layer_flow(surface, direction) });
    });
    flows[0]
        .iter()
        .zip(&flows[1])
        .map(|(hills, layer)| (hills + layer - direction).normalize_or(direction) * hills.length())
        .collect()
}

fn layer_flow(surface: &[f32], direction: Vec2) -> Vec<Vec2> {
    let lid = surface.iter().copied().fold(f32::MIN, f32::max) + LAYER_CLEARANCE;
    let depth: Vec<f32> = surface.iter().map(|surface| lid - surface).collect();
    let mut system = Level::between(&depth);
    let mut rhs = vec![0.0; WIND_DIM * WIND_DIM];
    let last = WIND_DIM - 1;
    for z in 0..WIND_DIM {
        for x in 0..WIND_DIM {
            let i = z * WIND_DIM + x;
            if x < last {
                let flux = system.x[i] * direction.x * WIND_CELL;
                rhs[i] += flux;
                rhs[i + 1] -= flux;
            }
            if z < last {
                let flux = system.z[i] * direction.y * WIND_CELL;
                rhs[i] += flux;
                rhs[i + WIND_DIM] -= flux;
            }
            for (on_border, outward) in [
                (x == 0, -direction.x),
                (x == last, direction.x),
                (z == 0, -direction.y),
                (z == last, direction.y),
            ] {
                if on_border {
                    system.border[i] += 2.0 * depth[i];
                    rhs[i] += depth[i] * outward * WIND_CELL;
                }
            }
        }
    }
    let potential = solve(system, &rhs);
    (0..WIND_DIM * WIND_DIM)
        .map(|i| direction + gradient(&potential, i % WIND_DIM, i / WIND_DIM))
        .collect()
}

fn hill_flow(surface: &[f32], direction: Vec2) -> Vec<Vec2> {
    let n = 2 * WIND_DIM;
    let mirrored = |i: usize| i.min(n - 1 - i);
    let mut spectrum: Vec<Vec2> = (0..n * n)
        .map(|i| Vec2::new(surface[mirrored(i / n) * WIND_DIM + mirrored(i % n)], 0.0))
        .collect();
    transform(&mut spectrum, n, -1.0);
    let wavenumber = |i: usize| {
        let i = if i < n / 2 {
            i as f32
        } else {
            i as f32 - n as f32
        };
        std::f32::consts::TAU * i / (n as f32 * WIND_CELL)
    };
    for (i, value) in spectrum.iter_mut().enumerate() {
        let k = Vec2::new(wavenumber(i % n), wavenumber(i / n));
        let length = k.length();
        let on_nyquist = i % n == n / 2 || i / n == n / 2;
        if length == 0.0 || on_nyquist {
            *value = Vec2::ZERO;
            continue;
        }
        let smoothing = (-0.5 * (length * HILL_SMOOTHING).powi(2)).exp();
        let gain = k.dot(direction) / length * smoothing / (n * n) as f32;
        *value = Vec2::new(value.x * k.x - value.y * k.y, value.y * k.x + value.x * k.y) * gain;
    }
    transform(&mut spectrum, n, 1.0);
    (0..WIND_DIM * WIND_DIM)
        .map(|i| direction + spectrum[i / WIND_DIM * n + i % WIND_DIM])
        .collect()
}

fn transform(values: &mut [Vec2], n: usize, sign: f32) {
    let twiddles: Vec<Vec2> = (0..n / 2)
        .map(|i| Vec2::from_angle(sign * std::f32::consts::TAU * i as f32 / n as f32))
        .collect();
    for _ in 0..2 {
        AsyncComputeTaskPool::get().scope(|scope| {
            for rows in values.chunks_mut(n * 64) {
                let twiddles = &twiddles;
                scope.spawn(async move {
                    for row in rows.chunks_exact_mut(n) {
                        transform_row(row, twiddles);
                    }
                });
            }
        });
        let source = values.to_vec();
        for (i, value) in values.iter_mut().enumerate() {
            *value = source[i % n * n + i / n];
        }
    }
}

fn transform_row(row: &mut [Vec2], twiddles: &[Vec2]) {
    let n = row.len();
    let shift = usize::BITS - n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> shift;
        if i < j {
            row.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        let stride = n / (2 * half);
        for block in row.chunks_exact_mut(2 * half) {
            let (low, high) = block.split_at_mut(half);
            for (i, (a, b)) in low.iter_mut().zip(high).enumerate() {
                let turned = twiddles[i * stride].rotate(*b);
                *b = *a - turned;
                *a += turned;
            }
        }
        half *= 2;
    }
}

fn median_over_water(velocity: &[Vec2], wet: &[f32]) -> f32 {
    let mut speeds: Vec<f32> = velocity
        .iter()
        .zip(wet)
        .filter(|(_, wet)| **wet > 0.5)
        .map(|(v, _)| v.length())
        .collect();
    if speeds.is_empty() {
        return 1.0;
    }
    let middle = speeds.len() / 2;
    *speeds.select_nth_unstable_by(middle, f32::total_cmp).1
}
