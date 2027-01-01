//! What the railway line looks like: rails on sleepers on a deck, carried on
//! pillars wherever the deck leaves the ground.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use crate::{
    ground::Column,
    track::{Frame, Track},
};

const GAUGE: f32 = 1.5;

const RAIL_WIDTH: f32 = 0.12;

const RAIL_HEIGHT: f32 = 0.16;

const SLEEPER_PITCH: f32 = 0.9;

const SLEEPER_SIZE: Vec3 = Vec3::new(2.5, 0.12, 0.28);

const DECK_WIDTH: f32 = 3.4;

const DECK_HEIGHT: f32 = 0.45;

const PILLAR_PITCH: f32 = 14.0;

const PILLAR_WIDTH: f32 = 1.3;

const PILLAR_MIN_HEIGHT: f32 = 0.6;

const PILLAR_FOOTING: f32 = 1.0;

const SEGMENT: f32 = 1.0;

/// Spawns the rails, sleepers, deck and pillars of `track`, the pillars
/// standing on the ground `column` reports.
pub fn spawn_trackbed(
    commands: &mut Commands,
    track: &Track,
    column: &dyn Fn(Vec2) -> Column,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let steel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.56, 0.6),
        metallic: 0.9,
        perceptual_roughness: 0.35,
        ..default()
    });
    let wood = materials.add(StandardMaterial {
        base_color: Color::srgb(0.3, 0.2, 0.12),
        perceptual_roughness: 0.9,
        ..default()
    });
    let concrete = materials.add(StandardMaterial {
        base_color: Color::srgb(0.62, 0.6, 0.56),
        perceptual_roughness: 0.95,
        ..default()
    });
    commands.spawn((Mesh3d(meshes.add(rails(track))), MeshMaterial3d(steel)));
    commands.spawn((Mesh3d(meshes.add(sleepers(track))), MeshMaterial3d(wood)));
    commands.spawn((
        Mesh3d(meshes.add(deck_and_pillars(track, column))),
        MeshMaterial3d(concrete),
    ));
}

fn stations(track: &Track, pitch: f32) -> impl Iterator<Item = f32> {
    let count = (track.length() / pitch).round().max(1.0) as usize;
    let step = track.length() / count as f32;
    (0..count).map(move |i| i as f32 * step)
}

fn rails(track: &Track) -> Mesh {
    let mut shape = Shape::default();
    for side in [-0.5, 0.5] {
        shape.sweep(track, |frame| {
            ring(
                frame,
                Vec2::new(side * GAUGE, -RAIL_HEIGHT / 2.0),
                Vec2::new(RAIL_WIDTH, RAIL_HEIGHT),
            )
        });
    }
    shape.mesh()
}

fn sleepers(track: &Track) -> Mesh {
    let mut shape = Shape::default();
    for at in stations(track, SLEEPER_PITCH) {
        let frame = track.frame(at);
        shape.cuboid(
            frame.position - frame.up * (RAIL_HEIGHT + SLEEPER_SIZE.y / 2.0),
            frame.right * SLEEPER_SIZE.x / 2.0,
            frame.up * SLEEPER_SIZE.y / 2.0,
            frame.forward * SLEEPER_SIZE.z / 2.0,
        );
    }
    shape.mesh()
}

fn deck_and_pillars(track: &Track, column: &dyn Fn(Vec2) -> Column) -> Mesh {
    let deck_top = RAIL_HEIGHT + SLEEPER_SIZE.y;
    let mut shape = Shape::default();
    shape.sweep(track, |frame| {
        ring(
            frame,
            Vec2::new(0.0, -deck_top - DECK_HEIGHT / 2.0),
            Vec2::new(DECK_WIDTH, DECK_HEIGHT),
        )
    });
    for at in stations(track, PILLAR_PITCH) {
        let frame = track.frame(at);
        let top = frame.position.y - deck_top - DECK_HEIGHT;
        let ground = column(frame.position.xz()).ground;
        if top - ground < PILLAR_MIN_HEIGHT {
            continue;
        }
        let bottom = ground - PILLAR_FOOTING;
        let along = frame.forward.with_y(0.0).normalize();
        shape.cuboid(
            frame.position.with_y((top + bottom) / 2.0),
            frame.right * PILLAR_WIDTH / 2.0,
            Vec3::Y * (top - bottom) / 2.0,
            along * PILLAR_WIDTH / 2.0,
        );
    }
    shape.mesh()
}

fn ring(frame: Frame, centre: Vec2, size: Vec2) -> [Vec3; 4] {
    let at = frame.position + frame.right * centre.x + frame.up * centre.y;
    let half_across = frame.right * size.x / 2.0;
    let half_up = frame.up * size.y / 2.0;
    [
        at - half_across + half_up,
        at + half_across + half_up,
        at + half_across - half_up,
        at - half_across - half_up,
    ]
}

#[derive(Default)]
struct Shape {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl Shape {
    fn quad(&mut self, corners: [Vec3; 4], outward: Vec3) {
        let mut corners = corners;
        let mut normal = (corners[1] - corners[0])
            .cross(corners[3] - corners[0])
            .normalize_or_zero();
        if normal.dot(outward) < 0.0 {
            corners.swap(1, 3);
            normal = -normal;
        }
        let first = self.positions.len() as u32;
        for corner in corners {
            self.positions.push(corner.to_array());
            self.normals.push(normal.to_array());
        }
        self.indices
            .extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }

    fn cuboid(&mut self, centre: Vec3, half_x: Vec3, half_y: Vec3, half_z: Vec3) {
        for (out, a, b) in [
            (half_x, half_y, half_z),
            (half_y, half_z, half_x),
            (half_z, half_x, half_y),
        ] {
            for out in [out, -out] {
                let face = centre + out;
                self.quad(
                    [face - a - b, face + a - b, face + a + b, face - a + b],
                    out,
                );
            }
        }
    }

    fn sweep(&mut self, track: &Track, ring_at: impl Fn(Frame) -> [Vec3; 4]) {
        let rings: Vec<[Vec3; 4]> = stations(track, SEGMENT)
            .map(|at| ring_at(track.frame(at)))
            .collect();
        for (i, rear) in rings.iter().enumerate() {
            let front = &rings[(i + 1) % rings.len()];
            let centre = rear.iter().chain(front).sum::<Vec3>() / 8.0;
            for side in 0..4 {
                let next = (side + 1) % 4;
                let corners = [rear[side], front[side], front[next], rear[next]];
                let outward = corners.iter().sum::<Vec3>() / 4.0 - centre;
                self.quad(corners, outward);
            }
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cuboids_faces_all_point_away_from_its_centre() {
        let centre = Vec3::new(3.0, -2.0, 5.0);
        let mut shape = Shape::default();
        shape.cuboid(centre, Vec3::X, Vec3::Y * 2.0, Vec3::NEG_Z * 0.5);
        assert_eq!(shape.positions.len(), 24);
        for triangle in shape.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(shape.positions[triangle[k] as usize]));
            let wound = (b - a).cross(c - a);
            let stored = Vec3::from(shape.normals[triangle[0] as usize]);
            assert!(wound.dot(a - centre) > 0.0);
            assert!(wound.normalize().abs_diff_eq(stored, 1e-5));
        }
    }
}
