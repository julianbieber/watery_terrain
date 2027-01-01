//! A train on a round trip through the shipped terrain, with a camera riding
//! along: over the coastal hills on a deck, out over the sea on a bridge, and
//! for a stretch of the crossing down into the water, which it ploughs
//! through, raising a wave that rocks the buoys moored beside the line.

#![recursion_limit = "256"]

use avian3d::prelude::{Collider, RigidBody, SleepingDisabled};
use bevy::{
    camera::{Exposure, PhysicalCameraParameters},
    feathers::palette::WHITE,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    light::CascadeShadowConfigBuilder,
    prelude::*,
};
use bevy_sky_gradient::{
    ambient_driver::AmbientPaletteBuilder,
    aurora::{AuroraPlugin, AuroraSettings},
    cycle::{SkyCyclePlugin, SkyTime, SkyTimeSettings},
    plugin::{SkyPlugin, SkyboxMagnetTag},
    prelude::{AmbientDriverPlugin, GradientDriverPlugin, SkyPalette, SkyPaletteBuilder},
    sun::{SunDriverPlugin, SunSettings},
};
use watery_terrain::{
    FollowTerrainMarker, SpawnWateryTerrain, WaterDisplacement, WateryTerrainPlugin,
    WateryTerrainSystems, WorldChunks,
};
use watery_terrain_clipmap::{ClipmapPlugin, SpawnClipmapSurfaces, TerrainHeightMapMesh};

use crate::{
    camera::{ChaseCamera, ChaseCameraPlugin, chase_pose},
    ground::column_at,
    track::Track,
    trackbed::spawn_trackbed,
    train::{Line, Train, TrainPlugin, TrainSystems, spawn_train},
};

mod camera;
mod ground;
mod track;
mod trackbed;
mod train;

const TERRAIN_DIR: &str = "assets/terrain";

const WAYPOINTS: [Vec2; 9] = [
    Vec2::new(500.0, 160.0),
    Vec2::new(500.0, -160.0),
    Vec2::new(380.0, -280.0),
    Vec2::new(230.0, -270.0),
    Vec2::new(140.0, -150.0),
    Vec2::new(160.0, 40.0),
    Vec2::new(130.0, 190.0),
    Vec2::new(240.0, 290.0),
    Vec2::new(380.0, 290.0),
];

const AFTERNOON: f32 = 600.0;

const RUN_UP: f32 = 140.0;

const BUOYS: usize = 8;

const BUOY_RADIUS: f32 = 0.5;

const BUOY_OFFSET: f32 = 7.0;

const BUOY_DROP: f32 = 1.0;

#[derive(States, Clone, Copy, Eq, PartialEq, Hash, Debug, Default)]
enum Ride {
    #[default]
    Running,
}

fn main() -> AppExit {
    App::new()
        .add_plugins((
            DefaultPlugins,
            sky(),
            ClipmapPlugin,
            WateryTerrainPlugin {
                active: Ride::Running,
            },
            TrainPlugin,
            ChaseCameraPlugin,
        ))
        .init_state::<Ride>()
        .configure_sets(Update, TrainSystems.before(WateryTerrainSystems))
        .add_systems(OnEnter(Ride::Running), (lay_out, show_keys))
        .add_systems(Update, single_shadow_cascade)
        .run()
}

fn sky() -> SkyPlugin {
    SkyPlugin::builder()
        .set_sun_driver(SunDriverPlugin {
            sun_settings: SunSettings {
                sun_color: vec4(1.0, 1.0, 0.5, 1.0),
                illuminance: 1000.0,
                sun_strength: 4.2,
                sun_sharpness: 364.0,
                sun_light_color: WHITE,
            },
            spawn_default_sun_light: true,
        })
        .set_aurora(AuroraPlugin {
            aurora_settings: AuroraSettings {
                render_texture_percent: 0.25,
                ..default()
            },
        })
        .set_cycle(SkyCyclePlugin {
            sky_time_settings: SkyTimeSettings {
                day_time_sec: 900.0,
                night_time_sec: 40.0,
                sunrise_time_sec: 30.0,
                sunset_time_sec: 30.0,
            },
            sky_time: SkyTime::default().with_time(AFTERNOON),
        })
        .set_gradient_driver(GradientDriverPlugin {
            sky_palette_builder: SkyPaletteBuilder::default()
                .with_day(
                    SkyPalette::default()
                        .with_a(Vec3::new(0.2, 0.2, 0.5))
                        .with_brightness(0.4),
                )
                .with_night(
                    SkyPalette::default()
                        .with_a(Vec3::splat(0.1))
                        .with_brightness(0.0),
                ),
        })
        .set_ambient_driver(AmbientDriverPlugin {
            ambient_palette_builder: AmbientPaletteBuilder::default()
                .with_day_brightness(40.0)
                .with_night_brightness(2.0),
        })
        .build()
}

fn lay_out(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
) {
    let terrain = WorldChunks::load(TERRAIN_DIR);
    let column = |xz: Vec2| column_at(&terrain, xz);
    let track = Track::lay(&WAYPOINTS, &column);
    let dip = track.dip().expect("the line crosses the sea");
    let head = dip.start - RUN_UP;

    spawn_trackbed(&mut commands, &track, &column, &mut meshes, &mut materials);
    spawn_train(&mut commands, &track, head, &mut meshes, &mut materials);

    let buoy = meshes.add(Sphere::new(BUOY_RADIUS));
    let paint = materials.add(Color::srgb(0.95, 0.45, 0.05));
    for index in 0..BUOYS {
        let along = dip.start + (dip.end - dip.start) * (index as f32 + 0.5) / BUOYS as f32;
        let side = if index % 2 == 0 { 1.0 } else { -1.0 };
        let frame = track.frame(along);
        let mooring = frame.position.xz() + frame.right.xz() * side * BUOY_OFFSET;
        commands.spawn((
            Transform::from_xyz(mooring.x, column(mooring).surface() + BUOY_DROP, mooring.y),
            WaterDisplacement {
                radius: BUOY_RADIUS,
            },
            Collider::sphere(BUOY_RADIUS),
            RigidBody::Dynamic,
            SleepingDisabled,
            Mesh3d(buoy.clone()),
            MeshMaterial3d(paint.clone()),
        ));
    }

    let camera = chase_pose(&track, head, &column);
    commands.spawn((
        Camera3d::default(),
        camera,
        ChaseCamera::default(),
        FollowTerrainMarker,
        SkyboxMagnetTag,
        Exposure::from_physical_camera(PhysicalCameraParameters {
            aperture_f_stops: 1.0,
            shutter_speed_s: 1.0 / 125.0,
            sensitivity_iso: 100.0,
            sensor_height: 0.01866,
        }),
    ));

    commands.insert_resource(Train::starting_at(head));
    commands.insert_resource(Line(track));
    commands.queue(SpawnWateryTerrain {
        terrain,
        centre: camera.translation,
    });
    commands.queue(SpawnClipmapSurfaces {
        clipmap: TerrainHeightMapMesh {
            smallest_quad: 0.1,
            rings: 5,
            smallest_quad_count: 240,
        },
        water: exported_material(&asset_server, "output/water", ImageAddressMode::Repeat),
        land: exported_material(
            &asset_server,
            "output/combined",
            ImageAddressMode::ClampToEdge,
        ),
    });
}

fn show_keys(mut commands: Commands) {
    commands.spawn((
        Text::new("C  change the view\nUp / Down  speed the train up or slow it down"),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            top: px(12),
            ..default()
        },
    ));
}

fn single_shadow_cascade(mut commands: Commands, suns: Query<Entity, Added<DirectionalLight>>) {
    for sun in &suns {
        commands.entity(sun).insert(
            CascadeShadowConfigBuilder {
                num_cascades: 1,
                ..default()
            }
            .build(),
        );
    }
}

fn exported_material(
    asset_server: &AssetServer,
    dir: &str,
    address_mode_u: ImageAddressMode,
) -> StandardMaterial {
    let load = |name: &str, is_srgb: bool| -> Handle<Image> {
        asset_server
            .load_builder()
            .with_settings(move |settings: &mut ImageLoaderSettings| {
                settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u,
                    address_mode_v: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::linear()
                });
                settings.is_srgb = is_srgb;
            })
            .load(format!("{dir}/{name}.ktx2"))
    };
    let orm = load("orm", false);
    StandardMaterial {
        base_color_texture: Some(load("base_color", true)),
        normal_map_texture: Some(load("normal", false)),
        occlusion_texture: Some(orm.clone()),
        metallic_roughness_texture: Some(orm),
        perceptual_roughness: 1.0,
        metallic: 1.0,
        reflectance: 1.0,
        ..default()
    }
}
