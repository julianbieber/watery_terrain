//! Reading the terrain and its resting water at a place in the world, for
//! laying things out on it.

use bevy::prelude::*;
use watery_terrain::{
    WorldChunks,
    grid::{CELL_SIZE, CHUNK_DIM, ChunkCoord, WORLD_DIM},
};

/// The ground height and the depth of water standing on it, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub ground: f32,
    pub water: f32,
}

impl Column {
    pub fn surface(&self) -> f32 {
        self.ground + self.water
    }
}

/// The column at `xz`, or the nearest one of the world when `xz` lies outside
/// it. The water is what the chunk held when it was loaded or last left the
/// window.
pub fn column_at(world: &WorldChunks, xz: Vec2) -> Column {
    let cell = (xz / CELL_SIZE + WORLD_DIM as f32 / 2.0)
        .floor()
        .clamp(Vec2::ZERO, Vec2::splat((WORLD_DIM - 1) as f32))
        .as_uvec2();
    let chunk = world.get(ChunkCoord::new(
        (cell.x / CHUNK_DIM) as i32,
        (cell.y / CHUNK_DIM) as i32,
    ));
    let local = cell % CHUNK_DIM;
    let index = (local.y * CHUNK_DIM + local.x) as usize;
    Column {
        ground: chunk.terrain[index],
        water: chunk.water[index],
    }
}
