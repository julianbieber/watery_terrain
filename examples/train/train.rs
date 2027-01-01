//! The train: a locomotive and coaches that run round the line at a speed the
//! arrow keys set, pushing the water aside wherever the line takes them into
//! it.

use std::f32::consts::FRAC_PI_2;

use avian3d::prelude::LinearVelocity;
use bevy::prelude::*;
use watery_terrain::WaterDisplacement;

use crate::track::Track;

const COACHES: usize = 4;

const CAR_PITCH: f32 = 7.8;

const BOGIE_OFFSET: f32 = 2.4;

const HULL_RADIUS: f32 = 1.3;

const HULL_HEIGHT: f32 = 1.5;

const HULL_OFFSETS: [f32; 5] = [-2.8, -1.4, 0.0, 1.4, 2.8];

const CRUISING_SPEED: f32 = 14.0;

const TOP_SPEED: f32 = 30.0;

const THROTTLE: f32 = 6.0;

/// Metres from the middle of the locomotive to the middle of the last coach.
pub const TRAIN_LENGTH: f32 = COACHES as f32 * CAR_PITCH;

/// The line the train runs on.
#[derive(Resource)]
pub struct Line(pub Track);

/// Where the middle of the locomotive is along the [`Line`], and how fast it
/// moves along it, in metres per second.
#[derive(Resource)]
pub struct Train {
    pub head: f32,
    pub speed: f32,
}

impl Train {
    pub fn starting_at(head: f32) -> Self {
        Self {
            head,
            speed: CRUISING_SPEED,
        }
    }
}

#[derive(Component)]
struct Car {
    behind: f32,
}

#[derive(Component)]
struct Hull {
    behind: f32,
}

/// Runs the train along the [`Line`] once both it and the [`Train`] exist.
pub struct TrainPlugin;

/// The systems that move the train, for ordering what watches it after them.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TrainSystems;

impl Plugin for TrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (set_speed, advance, (place_cars, place_hulls))
                .chain()
                .in_set(TrainSystems)
                .run_if(resource_exists::<Line>)
                .run_if(resource_exists::<Train>),
        );
    }
}

fn set_speed(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, mut train: ResMut<Train>) {
    let throttle =
        f32::from(keys.pressed(KeyCode::ArrowUp) as i8 - keys.pressed(KeyCode::ArrowDown) as i8);
    if throttle != 0.0 {
        train.speed = (train.speed + throttle * THROTTLE * time.delta_secs()).clamp(0.0, TOP_SPEED);
    }
}

fn advance(time: Res<Time>, line: Res<Line>, mut train: ResMut<Train>) {
    train.head = (train.head + train.speed * time.delta_secs()).rem_euclid(line.0.length());
}

fn place_cars(line: Res<Line>, train: Res<Train>, mut cars: Query<(&Car, &mut Transform)>) {
    for (car, mut transform) in &mut cars {
        *transform = car_pose(&line.0, train.head - car.behind);
    }
}

fn place_hulls(
    line: Res<Line>,
    train: Res<Train>,
    mut hulls: Query<(&Hull, &mut Transform, &mut LinearVelocity)>,
) {
    for (hull, mut transform, mut velocity) in &mut hulls {
        let frame = line.0.frame(train.head - hull.behind);
        transform.translation = frame.position + frame.up * HULL_HEIGHT;
        velocity.0 = frame.forward * train.speed;
    }
}

fn car_pose(track: &Track, at: f32) -> Transform {
    let front = track.position(at + BOGIE_OFFSET);
    let rear = track.position(at - BOGIE_OFFSET);
    Transform::from_translation((front + rear) / 2.0).looking_to(front - rear, Vec3::Y)
}

/// Spawns the train on `track` with the middle of its locomotive at `head`,
/// each car with the spheres that displace the water along its body.
pub fn spawn_train(
    commands: &mut Commands,
    track: &Track,
    head: f32,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mut paint = |color: Color, metallic: f32, roughness: f32| {
        materials.add(StandardMaterial {
            base_color: color,
            metallic,
            perceptual_roughness: roughness,
            ..default()
        })
    };
    let livery = Livery {
        black: paint(Color::srgb(0.05, 0.05, 0.06), 0.6, 0.45),
        green: paint(Color::srgb(0.05, 0.3, 0.16), 0.3, 0.4),
        red: paint(Color::srgb(0.65, 0.08, 0.06), 0.2, 0.5),
        cream: paint(Color::srgb(0.9, 0.85, 0.7), 0.0, 0.6),
        glass: paint(Color::srgb(0.08, 0.12, 0.16), 0.8, 0.1),
        brass: paint(Color::srgb(0.85, 0.65, 0.25), 1.0, 0.3),
        roof: paint(Color::srgb(0.3, 0.31, 0.33), 0.2, 0.7),
    };

    for index in 0..=COACHES {
        let behind = index as f32 * CAR_PITCH;
        let mut car = commands.spawn((
            Car { behind },
            car_pose(track, head - behind),
            Visibility::default(),
        ));
        if index == 0 {
            car.with_children(|parent| locomotive(parent, meshes, &livery));
        } else {
            car.with_children(|parent| coach(parent, meshes, &livery));
        }
        for offset in HULL_OFFSETS {
            let frame = track.frame(head - behind + offset);
            commands.spawn((
                Hull {
                    behind: behind - offset,
                },
                Transform::from_translation(frame.position + frame.up * HULL_HEIGHT),
                LinearVelocity::default(),
                WaterDisplacement {
                    radius: HULL_RADIUS,
                },
            ));
        }
    }
}

struct Livery {
    black: Handle<StandardMaterial>,
    green: Handle<StandardMaterial>,
    red: Handle<StandardMaterial>,
    cream: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    brass: Handle<StandardMaterial>,
    roof: Handle<StandardMaterial>,
}

fn part(
    parent: &mut ChildSpawnerCommands,
    mesh: Handle<Mesh>,
    material: &Handle<StandardMaterial>,
    transform: Transform,
) {
    parent.spawn((Mesh3d(mesh), MeshMaterial3d(material.clone()), transform));
}

fn wheels(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    radius: f32,
    axles: &[f32],
) {
    let wheel = meshes.add(Cylinder::new(radius, 0.14));
    for z in axles {
        for x in [-0.75, 0.75] {
            part(
                parent,
                wheel.clone(),
                material,
                Transform::from_xyz(x, radius, *z).with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
            );
        }
    }
}

fn locomotive(parent: &mut ChildSpawnerCommands, meshes: &mut Assets<Mesh>, livery: &Livery) {
    let along = Quat::from_rotation_x(FRAC_PI_2);
    let mut add = |shape: Mesh, material: &Handle<StandardMaterial>, transform: Transform| {
        part(parent, meshes.add(shape), material, transform);
    };
    add(
        Cuboid::new(2.0, 0.35, 7.2).into(),
        &livery.black,
        Transform::from_xyz(0.0, 0.95, 0.0),
    );
    add(
        Cylinder::new(0.85, 4.4).into(),
        &livery.green,
        Transform::from_xyz(0.0, 2.0, -1.2).with_rotation(along),
    );
    add(
        Cylinder::new(0.9, 0.5).into(),
        &livery.black,
        Transform::from_xyz(0.0, 2.0, -3.4).with_rotation(along),
    );
    add(
        Cylinder::new(0.24, 0.9).into(),
        &livery.black,
        Transform::from_xyz(0.0, 3.2, -3.1),
    );
    add(
        Sphere::new(0.38).into(),
        &livery.brass,
        Transform::from_xyz(0.0, 2.85, -1.3),
    );
    add(
        Cuboid::new(2.3, 2.1, 2.2).into(),
        &livery.green,
        Transform::from_xyz(0.0, 2.15, 2.3),
    );
    add(
        Cuboid::new(2.34, 0.6, 1.4).into(),
        &livery.glass,
        Transform::from_xyz(0.0, 2.7, 2.3),
    );
    add(
        Cuboid::new(2.6, 0.12, 2.6).into(),
        &livery.roof,
        Transform::from_xyz(0.0, 3.26, 2.3),
    );
    add(
        Cuboid::new(2.3, 0.45, 0.2).into(),
        &livery.red,
        Transform::from_xyz(0.0, 0.85, -3.7),
    );
    add(
        Sphere::new(0.18).into(),
        &livery.brass,
        Transform::from_xyz(0.0, 3.0, -3.6),
    );
    wheels(parent, meshes, &livery.red, 0.7, &[-0.6, 0.9, 2.4]);
    wheels(parent, meshes, &livery.red, 0.4, &[-2.6]);
}

fn coach(parent: &mut ChildSpawnerCommands, meshes: &mut Assets<Mesh>, livery: &Livery) {
    let mut add = |shape: Cuboid, material: &Handle<StandardMaterial>, height: f32| {
        part(
            parent,
            meshes.add(shape),
            material,
            Transform::from_xyz(0.0, height, 0.0),
        );
    };
    add(Cuboid::new(2.1, 0.25, 6.9), &livery.black, 0.9);
    add(Cuboid::new(2.3, 0.75, 6.7), &livery.red, 1.4);
    add(Cuboid::new(2.3, 0.95, 6.7), &livery.cream, 2.25);
    add(Cuboid::new(2.34, 0.6, 5.9), &livery.glass, 2.25);
    add(Cuboid::new(2.5, 0.14, 7.0), &livery.roof, 2.79);
    wheels(parent, meshes, &livery.black, 0.42, &[-2.9, -1.9, 1.9, 2.9]);
}
