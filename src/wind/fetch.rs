//! How much open water the wind has crossed before each place.

use bevy::{prelude::*, tasks::AsyncComputeTaskPool};

use super::{WIND_CELL, WIND_DIM};

const SECTOR_HALF_WIDTH_DEGREES: f32 = 30.0;

const AZIMUTHS: usize = 15;

/// Metres of open water after which the wind's waves are fully grown.
pub const FULL_FETCH: f32 = 320.0;

/// Metres of open water upwind of each cell along the local `headings`, up to
/// [`FULL_FETCH`], from the share of each cell that is `wet`. Land next to
/// water has the water's value.
pub fn open_water_upwind(wet: &[f32], headings: &[Vec2]) -> Vec<f32> {
    shore_filled(&sector_fetch(wet, headings), wet)
}

fn sector_fetch(wet: &[f32], headings: &[Vec2]) -> Vec<f32> {
    let bearings: Vec<(Vec2, f32)> = (0..AZIMUTHS)
        .map(|i| (i as f32 / (AZIMUTHS - 1) as f32 * 2.0 - 1.0) * SECTOR_HALF_WIDTH_DEGREES)
        .map(|degrees| {
            let turn = Vec2::from_angle(degrees.to_radians());
            (turn, turn.x * turn.x)
        })
        .collect();
    let total: f32 = bearings.iter().map(|(_, weight)| weight).sum();
    let mut mean = vec![0.0; WIND_DIM * WIND_DIM];
    AsyncComputeTaskPool::get().scope(|scope| {
        for (z, row) in mean.as_chunks_mut::<WIND_DIM>().0.iter_mut().enumerate() {
            let bearings = &bearings;
            scope.spawn(async move {
                for (x, mean) in row.iter_mut().enumerate() {
                    if wet[z * WIND_DIM + x] > 0.0 {
                        *mean = bearings
                            .iter()
                            .map(|(turn, weight)| weight * fetch(wet, headings, x, z, *turn))
                            .sum::<f32>()
                            / total;
                    }
                }
            });
        }
    });
    mean
}

fn fetch(wet: &[f32], headings: &[Vec2], x: usize, z: usize, turn: Vec2) -> f32 {
    let mut at = Vec2::new(x as f32, z as f32);
    let (mut open, mut fetch) = (1.0, 0.0);
    for step in 0..(FULL_FETCH / WIND_CELL) as usize {
        let cell = at.round().as_ivec2();
        if cell.min_element() < 0 || cell.max_element() >= WIND_DIM as i32 {
            return fetch + open * (FULL_FETCH - step as f32 * WIND_CELL);
        }
        let i = cell.y as usize * WIND_DIM + cell.x as usize;
        open *= wet[i];
        if open < 0.01 {
            break;
        }
        fetch += open * WIND_CELL;
        at -= turn.rotate(headings[i]);
    }
    fetch
}

fn shore_filled(values: &[f32], wet: &[f32]) -> Vec<f32> {
    let weighted: Vec<f32> = values.iter().zip(wet).map(|(v, w)| v * w).collect();
    let (sums, shares) = (blur(&weighted), blur(wet));
    sums.iter()
        .zip(&shares)
        .map(|(sum, share)| if *share > 1e-4 { sum / share } else { 0.0 })
        .collect()
}

fn blur(field: &[f32]) -> Vec<f32> {
    let around = |i: usize| [i.saturating_sub(1), i, (i + 1).min(WIND_DIM - 1)];
    (0..WIND_DIM * WIND_DIM)
        .map(|i| {
            let mut sum = 0.0;
            for (z, down) in around(i / WIND_DIM).into_iter().zip([1.0, 2.0, 1.0]) {
                for (x, across) in around(i % WIND_DIM).into_iter().zip([1.0, 2.0, 1.0]) {
                    sum += field[z * WIND_DIM + x] * down * across;
                }
            }
            sum / 16.0
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_counts_the_water_since_the_shore_in_every_direction() {
        let centre = Vec2::splat(WIND_DIM as f32 / 2.0);
        for degrees in [0.0, 37.0, 90.0, 180.0, 235.0] {
            let along = Vec2::from_angle(f32::to_radians(degrees));
            let wet: Vec<f32> = (0..WIND_DIM * WIND_DIM)
                .map(|i| Vec2::new((i % WIND_DIM) as f32, (i / WIND_DIM) as f32) - centre)
                .map(|place| f32::from(place.dot(along) > 0.0))
                .collect();
            let headings = vec![along; WIND_DIM * WIND_DIM];
            let place = (centre + along * 50.0).round().as_uvec2();
            let open = fetch(&wet, &headings, place.x as usize, place.y as usize, Vec2::X);
            assert!(
                (open - 50.0 * WIND_CELL).abs() < 2.0 * WIND_CELL,
                "{degrees}: {open}"
            );
        }
    }

    #[test]
    fn fetch_follows_a_bent_wind_around_land() {
        let wet: Vec<f32> = (0..WIND_DIM * WIND_DIM)
            .map(|i| f32::from(i % WIND_DIM > 200))
            .collect();
        let straight = vec![Vec2::X; WIND_DIM * WIND_DIM];
        let bent: Vec<Vec2> = (0..WIND_DIM * WIND_DIM)
            .map(|i| if i % WIND_DIM < 210 { Vec2::Y } else { Vec2::X })
            .collect();
        let short = fetch(&wet, &straight, 215, 300, Vec2::X);
        let long = fetch(&wet, &bent, 215, 300, Vec2::X);
        assert!(long > 3.0 * short, "{short} {long}");
    }
}
