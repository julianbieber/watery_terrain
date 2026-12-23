//! Solves for the potential on the wind's cells whose slopes carry given
//! flows, through edges of differing conductance.

use bevy::prelude::*;

use super::WIND_DIM;

const SOLVER_TOLERANCE: f64 = 1e-4;

const SOLVER_MAX_ITERATIONS: usize = 200;

pub struct Level {
    n: usize,
    pub x: Vec<f32>,
    pub z: Vec<f32>,
    pub border: Vec<f32>,
}

impl Level {
    pub fn between(cells: &[f32]) -> Self {
        let n = WIND_DIM;
        let mean_with = |i: usize, other: usize| (cells[i] + cells[other]) * 0.5;
        Self {
            n,
            x: (0..n * n)
                .map(|i| {
                    if i % n + 1 < n {
                        mean_with(i, i + 1)
                    } else {
                        0.0
                    }
                })
                .collect(),
            z: (0..n * n)
                .map(|i| {
                    if i / n + 1 < n {
                        mean_with(i, i + n)
                    } else {
                        0.0
                    }
                })
                .collect(),
            border: vec![0.0; n * n],
        }
    }

    fn halved(&self) -> Self {
        let n = self.n / 2;
        let mut coarse = Self {
            n,
            x: vec![0.0; n * n],
            z: vec![0.0; n * n],
            border: vec![0.0; n * n],
        };
        for z in 0..self.n {
            for x in 0..self.n {
                let i = z * self.n + x;
                let c = z / 2 * n + x / 2;
                if x % 2 == 1 {
                    coarse.x[c] += self.x[i] * 0.5;
                }
                if z % 2 == 1 {
                    coarse.z[c] += self.z[i] * 0.5;
                }
                coarse.border[c] += self.border[i] * 0.5;
            }
        }
        coarse
    }

    fn neighbours(&self, values: &[f32], x: usize, z: usize) -> (f32, f32) {
        let i = z * self.n + x;
        let mut sum = 0.0;
        let mut diagonal = self.border[i];
        let mut add = |conductance: f32, at: usize| {
            sum += conductance * values[at];
            diagonal += conductance;
        };
        if x > 0 {
            add(self.x[i - 1], i - 1);
        }
        if x + 1 < self.n {
            add(self.x[i], i + 1);
        }
        if z > 0 {
            add(self.z[i - self.n], i - self.n);
        }
        if z + 1 < self.n {
            add(self.z[i], i + self.n);
        }
        (sum, diagonal)
    }

    fn relax(&self, values: &mut [f32], rhs: &[f32], colour: usize) {
        for z in 0..self.n {
            for x in ((z + colour) % 2..self.n).step_by(2) {
                let (sum, diagonal) = self.neighbours(values, x, z);
                let i = z * self.n + x;
                values[i] = (rhs[i] + sum) / diagonal;
            }
        }
    }

    fn apply(&self, values: &[f32], out: &mut [f32]) {
        for z in 0..self.n {
            for x in 0..self.n {
                let (sum, diagonal) = self.neighbours(values, x, z);
                let i = z * self.n + x;
                out[i] = diagonal * values[i] - sum;
            }
        }
    }
}

/// The potential of each cell for the flow `rhs` out of it. It averages to zero
/// where no edge leads across the border.
pub fn solve(system: Level, rhs: &[f32]) -> Vec<f32> {
    let mut levels = vec![system];
    while levels[levels.len() - 1].n > 4 {
        levels.push(levels[levels.len() - 1].halved());
    }
    let mut values = vec![0.0; rhs.len()];
    let floating = levels[0].border.iter().all(|border| *border == 0.0);
    let mut residual = rhs.to_vec();
    if floating {
        remove_mean(&mut residual);
    }
    let target = dot(rhs, rhs) * SOLVER_TOLERANCE * SOLVER_TOLERANCE;
    if target == 0.0 {
        return values;
    }
    let mut search = v_cycle(&levels, &residual);
    let mut slope = dot(&residual, &search);
    let mut applied = vec![0.0; rhs.len()];
    let mut iterations = 0;
    while iterations < SOLVER_MAX_ITERATIONS && dot(&residual, &residual) > target {
        levels[0].apply(&search, &mut applied);
        let step = (slope / dot(&search, &applied)) as f32;
        for i in 0..values.len() {
            values[i] += step * search[i];
            residual[i] -= step * applied[i];
        }
        if floating {
            remove_mean(&mut residual);
        }
        let preconditioned = v_cycle(&levels, &residual);
        let next = dot(&residual, &preconditioned);
        let keep = (next / slope) as f32;
        slope = next;
        for (search, new) in search.iter_mut().zip(&preconditioned) {
            *search = new + keep * *search;
        }
        iterations += 1;
    }
    if floating {
        remove_mean(&mut values);
    }
    debug!("wind solve took {iterations} iterations");
    values
}

fn v_cycle(levels: &[Level], rhs: &[f32]) -> Vec<f32> {
    let level = &levels[0];
    let mut values = vec![0.0; rhs.len()];
    let sweeps = if levels.len() == 1 { 40 } else { 2 };
    for _ in 0..sweeps {
        level.relax(&mut values, rhs, 0);
        level.relax(&mut values, rhs, 1);
    }
    if levels.len() > 1 {
        let mut residual = vec![0.0; rhs.len()];
        level.apply(&values, &mut residual);
        let n = level.n / 2;
        let mut coarse_rhs = vec![0.0; n * n];
        for (i, applied) in residual.iter().enumerate() {
            coarse_rhs[i / level.n / 2 * n + i % level.n / 2] += rhs[i] - applied;
        }
        let correction = v_cycle(&levels[1..], &coarse_rhs);
        for (i, value) in values.iter_mut().enumerate() {
            *value += correction[i / level.n / 2 * n + i % level.n / 2];
        }
    }
    for _ in 0..sweeps {
        level.relax(&mut values, rhs, 1);
        level.relax(&mut values, rhs, 0);
    }
    values
}

fn dot(a: &[f32], b: &[f32]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| f64::from(*a) * f64::from(*b))
        .sum()
}

fn remove_mean(values: &mut [f32]) {
    let sum: f64 = values.iter().copied().map(f64::from).sum();
    let mean = (sum / values.len() as f64) as f32;
    for value in values {
        *value -= mean;
    }
}
