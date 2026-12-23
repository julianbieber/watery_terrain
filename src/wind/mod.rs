//! The wind over the world: the prevailing wind a host sets, and how the
//! terrain makes it differ from place to place.

mod crests;
mod fetch;
mod flow;
mod ground;
mod solver;

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::{
        RenderApp,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        storage::ShaderBuffer,
    },
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use bytemuck::{Pod, Zeroable};

pub(crate) use crests::WaveTrains;

use crate::{
    WateryTerrainSystems,
    chunks::{Chunk, WorldChunks},
    grid::{CELL_SIZE, ChunkCoord, WORLD_DIM},
};
use crests::{Wander, shift_along, train_shares};
use fetch::{FULL_FETCH, open_water_upwind};
use flow::Flow;
use ground::Ground;

/// Wind cells along each side of the world. The water shader reads it as
/// `constants::WIND_DIM`.
pub(crate) const WIND_DIM: usize = 512;

const WIND_CELL_CELLS: usize = WORLD_DIM as usize / WIND_DIM;

const WIND_CELL: f32 = WIND_CELL_CELLS as f32 * CELL_SIZE;

const HEIGHT_EXPONENT: f32 = 0.5;

const LENGTH_EXPONENT: f32 = 1.0 / 3.0;

/// The prevailing wind over the world. Hills and high ground turn it aside
/// from `direction`, a unit vector in world xz, and it raises waves that grow
/// with the open water it has crossed: `wavelength` metres between crests, at
/// `speed` metres per second, pushed by a pressure head of `head` metres of
/// water, after about 320 metres of it, and shorter, slower and lower ones
/// before. `speed` stays below the sim's 3 m/s wave speed limit, and
/// `wavelength` above one metre, for waves the grid can carry.
///
/// Changing it acts on the running world: `wavelength`, `speed` and `head` at
/// once, `direction` when the terrain's effect on it is worked out in the
/// background, until when the wind blows as before. A world just brought up
/// has no wind until then.
#[derive(Resource, Clone, Copy, Debug, PartialEq, ExtractResource)]
#[extract_app(RenderApp)]
pub struct Wind {
    pub direction: Vec2,
    pub wavelength: f32,
    pub speed: f32,
    pub head: f32,
}

impl Wind {
    /// Wind towards `degrees` counted from world +x towards +z.
    pub fn towards_degrees(degrees: f32, wavelength: f32, speed: f32, head: f32) -> Self {
        Self {
            direction: Vec2::from_angle(degrees.to_radians()),
            wavelength,
            speed,
            head,
        }
    }
}

impl Default for Wind {
    fn default() -> Self {
        Self::towards_degrees(
            DEFAULT_WIND_DEGREES,
            DEFAULT_WIND_WAVELENGTH,
            DEFAULT_WIND_SPEED,
            DEFAULT_WIND_HEAD,
        )
    }
}

/// Direction of the default [`Wind`], in degrees from world +x towards +z.
pub const DEFAULT_WIND_DEGREES: f32 = 0.0;

/// Crest spacing of the default [`Wind`], in metres.
pub const DEFAULT_WIND_WAVELENGTH: f32 = 4.0;

/// Speed of the default [`Wind`]'s crests, in metres per second.
pub const DEFAULT_WIND_SPEED: f32 = 1.25;

/// Pressure head of the default [`Wind`], in metres of water.
pub const DEFAULT_WIND_HEAD: f32 = 0.1;

/// Keeps [`WindField`] baked for the direction of [`Wind`] while a world is up.
pub(crate) struct WindPlugin;

impl Plugin for WindPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wind>();
        app.add_plugins((
            ExtractResourcePlugin::<Wind>::default(),
            ExtractResourcePlugin::<WindField>::default(),
        ));
        app.add_systems(
            Update,
            follow_wind_direction
                .run_if(resource_exists::<WindField>)
                .in_set(WateryTerrainSystems),
        );
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct WindCell {
    shift: [f32; 2],
    strength: f32,
    stretch: f32,
    trains: [u8; 4],
}

/// The wind at every place of the world, relative to the prevailing one:
/// `WIND_DIM` rows along world z of cells laid out as the water shader's
/// `WindCell`, baked for the prevailing `direction`, or calm without one.
/// Present while a world is up.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub(crate) struct WindField {
    pub cells: Handle<ShaderBuffer>,
    pub direction: Option<Vec2>,
}

#[derive(Resource, Default)]
struct Baking(Option<Task<BakedWind>>);

struct BakedWind {
    cells: Vec<WindCell>,
    direction: Vec2,
}

pub(crate) fn start_wind(mut commands: Commands, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    commands.insert_resource(WindField {
        cells: buffers.add(ShaderBuffer::with_size(
            (WIND_DIM * WIND_DIM * size_of::<WindCell>()) as u64,
            RenderAssetUsages::RENDER_WORLD,
        )),
        direction: None,
    });
    commands.insert_resource(Baking::default());
}

pub(crate) fn stop_wind(mut commands: Commands) {
    commands.remove_resource::<WindField>();
    commands.remove_resource::<Baking>();
}

fn follow_wind_direction(
    wind: Res<Wind>,
    terrain: Res<WorldChunks>,
    mut field: ResMut<WindField>,
    mut baking: ResMut<Baking>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let baked = baking.advance(wind.direction, field.direction, |direction| {
        let chunks: Vec<_> = terrain
            .coords()
            .map(|coord| (coord, terrain.get(coord).clone()))
            .collect();
        AsyncComputeTaskPool::get().spawn(async move { bake_wind(&chunks, direction) })
    });
    if let Some(baked) = baked {
        *field = WindField {
            cells: buffers.add(ShaderBuffer::new(
                bytemuck::cast_slice::<_, u8>(&baked.cells).to_vec(),
                RenderAssetUsages::RENDER_WORLD,
            )),
            direction: Some(baked.direction),
        };
    }
}

impl Baking {
    fn advance(
        &mut self,
        wanted: Vec2,
        held: Option<Vec2>,
        start: impl FnOnce(Vec2) -> Task<BakedWind>,
    ) -> Option<BakedWind> {
        match &mut self.0 {
            Some(task) => {
                let baked = check_ready(task)?;
                self.0 = None;
                Some(baked)
            }
            None => {
                if held != Some(wanted) {
                    self.0 = Some(start(wanted));
                }
                None
            }
        }
    }
}

fn bake_wind(terrain: &[(ChunkCoord, Chunk)], direction: Vec2) -> BakedWind {
    let ground = Ground::of(terrain);
    let flow = Flow::over(&ground, direction);
    let shift = shift_along(&flow.headings, direction, &ground.wet);
    let fetch = open_water_upwind(&ground.wet, &flow.headings);
    let wander = Wander::over_the_world();
    let shift: Vec<Vec2> = shift
        .iter()
        .zip(&wander.shift)
        .map(|(a, b)| a + b)
        .collect();
    let lead: Vec<f32> = shift.iter().map(|shift| shift.dot(direction)).collect();
    let cells = (0..WIND_DIM * WIND_DIM)
        .map(|i| {
            let crests = direction + gradient(&lead, i % WIND_DIM, i / WIND_DIM);
            WindCell {
                shift: shift[i].to_array(),
                strength: flow.speeds[i].powi(2) * growth(fetch[i], HEIGHT_EXPONENT),
                stretch: crests.length().recip().clamp(0.5, 2.0),
                trains: train_shares(growth(fetch[i], LENGTH_EXPONENT), wander.favours[i])
                    .map(|share| (share * 255.0).round() as u8),
            }
        })
        .collect();
    BakedWind { cells, direction }
}

fn growth(fetch: f32, exponent: f32) -> f32 {
    (fetch.max(0.0) / FULL_FETCH).powf(exponent)
}

fn gradient(field: &[f32], x: usize, z: usize) -> Vec2 {
    let (left, right) = (x.saturating_sub(1), (x + 1).min(WIND_DIM - 1));
    let (up, down) = (z.saturating_sub(1), (z + 1).min(WIND_DIM - 1));
    let row = z * WIND_DIM;
    Vec2::new(
        (field[row + right] - field[row + left]) / (right - left) as f32,
        (field[down * WIND_DIM + x] - field[up * WIND_DIM + x]) / (down - up) as f32,
    ) / WIND_CELL
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::TaskPool;
    use std::sync::mpsc;

    fn bake_once_told(told: mpsc::Receiver<()>, direction: Vec2) -> Task<BakedWind> {
        AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(async move {
            told.recv().expect("the test tells the bake to finish");
            BakedWind {
                cells: Vec::new(),
                direction,
            }
        })
    }

    fn finished(baking: &mut Baking, wanted: Vec2, held: Option<Vec2>) -> BakedWind {
        loop {
            let baked = baking.advance(wanted, held, |_| panic!("a bake is already running"));
            if let Some(baked) = baked {
                return baked;
            }
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_direction_changed_during_a_bake_is_baked_after_it() {
        let mut baking = Baking::default();
        let (tell, told) = mpsc::channel();
        assert!(
            baking
                .advance(Vec2::X, None, |wanted| bake_once_told(told, wanted))
                .is_none()
        );
        for passing in [Vec2::NEG_X, Vec2::NEG_Y, Vec2::Y] {
            let baked = baking.advance(passing, None, |_| panic!("a second bake started"));
            assert!(baked.is_none());
        }
        tell.send(()).unwrap();
        let first = finished(&mut baking, Vec2::Y, None);
        assert_eq!(first.direction, Vec2::X);

        let (tell, told) = mpsc::channel();
        tell.send(()).unwrap();
        baking.advance(Vec2::Y, Some(first.direction), |wanted| {
            bake_once_told(told, wanted)
        });
        let second = finished(&mut baking, Vec2::Y, Some(first.direction));
        assert_eq!(second.direction, Vec2::Y);
    }

    #[test]
    fn a_field_baked_for_the_wanted_direction_is_kept() {
        let mut baking = Baking::default();
        let baked = baking.advance(Vec2::X, Some(Vec2::X), |_| panic!("a bake started"));
        assert!(baked.is_none() && baking.0.is_none());
    }
}
