//! The terrain and its water as the wind meets them, averaged onto the wind's
//! cells.

use bevy::tasks::AsyncComputeTaskPool;

use super::{WIND_CELL_CELLS, WIND_DIM};
use crate::{
    chunks::Chunk,
    grid::{CHUNK_DIM, ChunkCoord},
};

const WET_DEPTH: f32 = 0.05;

/// Per cell the mean height of what the wind blows over, land or water, in
/// metres, and the share of the cell under water.
pub struct Ground {
    pub surface: Vec<f32>,
    pub wet: Vec<f32>,
}

impl Ground {
    pub fn of(terrain: &[(ChunkCoord, Chunk)]) -> Self {
        let span = CHUNK_DIM as usize / WIND_CELL_CELLS;
        let blocks = AsyncComputeTaskPool::get().scope(|scope| {
            for &(coord, ref chunk) in terrain {
                scope.spawn(async move { (coord, block_means(chunk, span)) });
            }
        });
        let mut ground = Self {
            surface: vec![0.0; WIND_DIM * WIND_DIM],
            wet: vec![0.0; WIND_DIM * WIND_DIM],
        };
        for (coord, means) in blocks {
            for (i, (surface, wet)) in means.into_iter().enumerate() {
                let x = coord.x as usize * span + i % span;
                let z = coord.z as usize * span + i / span;
                ground.surface[z * WIND_DIM + x] = surface;
                ground.wet[z * WIND_DIM + x] = wet;
            }
        }
        ground.continue_water_past_the_rim();
        ground
    }

    fn continue_water_past_the_rim(&mut self) {
        let last = WIND_DIM - 1;
        for n in 0..WIND_DIM {
            self.wet[n * WIND_DIM] = self.wet[n * WIND_DIM + 1];
            self.wet[n * WIND_DIM + last] = self.wet[n * WIND_DIM + last - 1];
        }
        for n in 0..WIND_DIM {
            self.wet[n] = self.wet[WIND_DIM + n];
            self.wet[last * WIND_DIM + n] = self.wet[(last - 1) * WIND_DIM + n];
        }
    }
}

fn block_means(chunk: &Chunk, span: usize) -> Vec<(f32, f32)> {
    let mut means = vec![(0.0, 0.0); span * span];
    for (row, (ground, water)) in chunk
        .terrain
        .as_chunks::<{ CHUNK_DIM as usize }>()
        .0
        .iter()
        .zip(chunk.water.as_chunks::<{ CHUNK_DIM as usize }>().0)
        .enumerate()
    {
        for (column, (ground, water)) in ground.iter().zip(water).enumerate() {
            let mean = &mut means[row / WIND_CELL_CELLS * span + column / WIND_CELL_CELLS];
            mean.0 += ground + water;
            mean.1 += f32::from(*water > WET_DEPTH);
        }
    }
    let cells = (WIND_CELL_CELLS * WIND_CELL_CELLS) as f32;
    for mean in &mut means {
        *mean = (mean.0 / cells, mean.1 / cells);
    }
    means
}
