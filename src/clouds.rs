//! Cloud heightmaps: a global RG32Float texture holding each cell's cloud base
//! altitude (R) and thickness (G), loaded from a raw f32 binary file.

use std::path::Path;

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages},
};

/// Texels along each side of the cloud texture. The world's WORLD_DIM cells
/// map onto this many texels, so each texel covers WORLD_DIM / CLOUD_DIM
/// world cells.
pub const CLOUD_DIM: u32 = 1024;

/// The cloud layer over the whole world: one texel per CLOUD_DIM-th of the
/// world on each axis, holding the cloud base altitude in R and the cloud
/// thickness in G. The cloud occupies [base, base + thickness] at each cell.
///
/// `top_max` and `base_min` are 1x1 R32Float textures holding the highest
/// cloud top and the lowest cloud base over the whole field, so the ray
/// march can reject rays that cannot enter the cloud's Y range.
#[derive(Resource, Clone)]
pub struct CloudField {
    pub texture: Handle<Image>,
    pub top_max: Handle<Image>,
    pub base_min: Handle<Image>,
}

fn scalar_texture(value: f32, images: &mut Assets<Image>) -> Handle<Image> {
    let mut image = Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        value.to_le_bytes().to_vec(),
        TextureFormat::R32Float,
        RenderAssetUsages::all(),
    );
    image.texture_descriptor.usage |=
        TextureUsages::STORAGE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
    images.add(image)
}

fn bounds(data: &[u8]) -> (f32, f32) {
    let mut top_max = f32::NEG_INFINITY;
    let mut base_min = f32::INFINITY;
    for pair in data.as_chunks::<8>().0 {
        let base = f32::from_le_bytes(pair[0..4].try_into().unwrap());
        let thickness = f32::from_le_bytes(pair[4..8].try_into().unwrap());
        if thickness > 0.0 {
            top_max = top_max.max(base + thickness);
            base_min = base_min.min(base);
        }
    }
    (top_max, base_min)
}

impl CloudField {
    /// Reads a raw f32 binary of `CLOUD_DIM * CLOUD_DIM` interleaved
    /// (base, thickness) pairs, row after row with rows along world z, and
    /// uploads it as an RG32Float texture.
    ///
    /// Panics if the file cannot be read or does not hold exactly
    /// `CLOUD_DIM * CLOUD_DIM * 2` f32 values.
    pub fn load(path: &Path, images: &mut Assets<Image>) -> Self {
        let data = std::fs::read(path)
            .unwrap_or_else(|error| panic!("reading cloud heightmap {}: {error}", path.display()));
        let expected = (CLOUD_DIM * CLOUD_DIM * 2 * 4) as usize;
        assert_eq!(
            data.len(),
            expected,
            "cloud heightmap {} holds {} bytes, expected {expected}",
            path.display(),
            data.len()
        );
        let (top_max, base_min) = bounds(&data);
        let mut image = Image::new(
            Extent3d {
                width: CLOUD_DIM,
                height: CLOUD_DIM,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rg32Float,
            RenderAssetUsages::all(),
        );
        image.texture_descriptor.usage |=
            TextureUsages::STORAGE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
        Self {
            texture: images.add(image),
            top_max: scalar_texture(top_max, images),
            base_min: scalar_texture(base_min, images),
        }
    }

    /// A flat cloud layer at `base` altitude with `thickness` vertically,
    /// generated in code rather than loaded from disk.
    pub fn uniform(base: f32, thickness: f32, images: &mut Assets<Image>) -> Self {
        let mut data = Vec::with_capacity((CLOUD_DIM * CLOUD_DIM * 2) as usize);
        for _ in 0..(CLOUD_DIM * CLOUD_DIM) {
            data.extend_from_slice(&base.to_le_bytes());
            data.extend_from_slice(&thickness.to_le_bytes());
        }
        let mut image = Image::new(
            Extent3d {
                width: CLOUD_DIM,
                height: CLOUD_DIM,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rg32Float,
            RenderAssetUsages::all(),
        );
        image.texture_descriptor.usage |=
            TextureUsages::STORAGE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
        Self {
            texture: images.add(image),
            top_max: scalar_texture(base + thickness, images),
            base_min: scalar_texture(base, images),
        }
    }
}
