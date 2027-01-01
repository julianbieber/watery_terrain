//! The camera that rides along with the train, from a view C cycles through.

use bevy::prelude::*;
use watery_terrain::WorldChunks;

use crate::{
    ground::{Column, column_at},
    track::Track,
    train::{Line, TRAIN_LENGTH, Train, TrainSystems},
};

const FOLLOW_RATE: f32 = 3.0;

const GROUND_CLEARANCE: f32 = 2.5;

const LOOK_HEIGHT: f32 = 1.8;

struct View {
    anchor_behind: f32,
    back: f32,
    side: f32,
    up: f32,
    look_behind: f32,
}

const VIEWS: [View; 4] = [
    View {
        anchor_behind: TRAIN_LENGTH * 0.4,
        back: 24.0,
        side: 17.0,
        up: 9.0,
        look_behind: TRAIN_LENGTH * 0.25,
    },
    View {
        anchor_behind: TRAIN_LENGTH * 0.45,
        back: 0.0,
        side: 26.0,
        up: 5.0,
        look_behind: TRAIN_LENGTH * 0.45,
    },
    View {
        anchor_behind: -24.0,
        back: 0.0,
        side: 7.0,
        up: 4.0,
        look_behind: TRAIN_LENGTH * 0.2,
    },
    View {
        anchor_behind: TRAIN_LENGTH * 0.5,
        back: 12.0,
        side: 0.0,
        up: 60.0,
        look_behind: TRAIN_LENGTH * 0.5,
    },
];

/// A camera kept beside the [`Train`] by [`ChaseCameraPlugin`], on the outside
/// of the loop and clear of the ground and the water.
#[derive(Component, Default)]
pub struct ChaseCamera {
    view: usize,
}

/// Moves every [`ChaseCamera`] with the train, after [`TrainSystems`].
pub struct ChaseCameraPlugin;

impl Plugin for ChaseCameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (cycle_view, follow_train)
                .chain()
                .after(TrainSystems)
                .run_if(resource_exists::<Line>)
                .run_if(resource_exists::<Train>)
                .run_if(resource_exists::<WorldChunks>),
        );
    }
}

/// Where a fresh [`ChaseCamera`] belongs while the middle of the locomotive
/// is at `head` on `track`.
pub fn chase_pose(track: &Track, head: f32, column: &dyn Fn(Vec2) -> Column) -> Transform {
    pose(track, head, &VIEWS[0], column)
}

fn pose(track: &Track, head: f32, view: &View, column: &dyn Fn(Vec2) -> Column) -> Transform {
    let anchor = track.frame(head - view.anchor_behind);
    let level = anchor.forward.with_y(0.0).normalize_or_zero();
    let mut eye =
        anchor.position - level * view.back + anchor.right * view.side + Vec3::Y * view.up;
    eye.y = eye.y.max(column(eye.xz()).surface() + GROUND_CLEARANCE);
    let target = track.position(head - view.look_behind) + Vec3::Y * LOOK_HEIGHT;
    Transform::from_translation(eye).looking_at(target, Vec3::Y)
}

fn cycle_view(keys: Res<ButtonInput<KeyCode>>, mut cameras: Query<&mut ChaseCamera>) {
    if keys.just_pressed(KeyCode::KeyC) {
        for mut camera in &mut cameras {
            camera.view = (camera.view + 1) % VIEWS.len();
        }
    }
}

fn follow_train(
    time: Res<Time>,
    line: Res<Line>,
    train: Res<Train>,
    world: Res<WorldChunks>,
    mut cameras: Query<(&ChaseCamera, &mut Transform)>,
) {
    let blend = 1.0 - (-FOLLOW_RATE * time.delta_secs()).exp();
    for (camera, mut transform) in &mut cameras {
        let wanted = pose(&line.0, train.head, &VIEWS[camera.view], &|xz| {
            column_at(&world, xz)
        });
        transform.translation = transform.translation.lerp(wanted.translation, blend);
        transform.rotation = transform.rotation.slerp(wanted.rotation, blend);
    }
}
