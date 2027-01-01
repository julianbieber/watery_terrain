//! The railway line: a closed loop laid over the terrain, which bridges
//! standing water and dips below the surface of the sea it crosses.

use std::ops::Range;

use bevy::prelude::*;

use crate::ground::Column;

const SAMPLE_SPACING: f32 = 1.0;

const CURVE_STEPS: usize = 64;

const MAX_GRADE: f32 = 0.08;

const BED_CLEARANCE: f32 = 0.8;

const BRIDGE_CLEARANCE: f32 = 3.0;

const WET_DEPTH: f32 = 0.05;

const SEA_DEPTH: f32 = 5.0;

const DIP_FRACTION: f32 = 0.35;

const DIP_DEPTH: f32 = 1.9;

const SMOOTHING_REACH: f32 = 16.0;

const SHOULDER: f32 = 2.0;

/// A closed loop of rail. Distances along it are metres of plan length from
/// an arbitrary start and wrap, so any value names a place on the loop.
pub struct Track {
    samples: Vec<Vec3>,
    spacing: f32,
    dip: Option<Range<f32>>,
}

/// Where the track is at one place and which way it runs there: `forward`
/// along the rails, `right` level and across them, `up` square to both.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub position: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

impl Track {
    /// Lays the loop through `waypoints` in order and back to the first, with
    /// the top of the rails clear of the ground `column` reports, on a bridge
    /// over water, never steeper than 8 %. In the middle of the longest
    /// stretch over deep water the rails run below the surface instead.
    ///
    /// Panics with fewer than three waypoints.
    pub fn lay(waypoints: &[Vec2], column: &dyn Fn(Vec2) -> Column) -> Track {
        assert!(
            waypoints.len() >= 3,
            "a loop needs at least three waypoints"
        );
        let (plan, spacing) = plan(waypoints);
        let count = plan.len();
        let centres: Vec<Column> = plan.iter().map(|at| column(*at)).collect();
        let sea = longest_run(
            &centres
                .iter()
                .map(|c| c.water > SEA_DEPTH)
                .collect::<Vec<_>>(),
        );
        let dip = sea.map(|(first, len)| {
            let skipped = (len as f32 * (1.0 - DIP_FRACTION) / 2.0) as usize;
            let dipped = ((len as f32 * DIP_FRACTION) as usize).max(1);
            ((first + skipped) % count, dipped)
        });
        let dipped = |i: usize| dip.is_some_and(|(first, len)| (i + count - first) % count < len);

        let wanted: Vec<f32> = (0..count)
            .map(|i| {
                let centre = centres[i];
                if dipped(i) {
                    return centre.surface() - DIP_DEPTH;
                }
                let across = (plan[(i + 1) % count] - plan[(i + count - 1) % count])
                    .perp()
                    .normalize_or_zero()
                    * SHOULDER;
                let highest = [-across, across]
                    .into_iter()
                    .map(|offset| column(plan[i] + offset).surface())
                    .fold(centre.surface(), f32::max);
                if centre.water > WET_DEPTH {
                    highest + BRIDGE_CLEARANCE
                } else {
                    highest + BED_CLEARANCE
                }
            })
            .collect();

        let reach = (SMOOTHING_REACH / spacing).ceil() as usize;
        let mut heights = widened(&wanted, reach);
        limit_grade(&mut heights, MAX_GRADE * spacing);
        for _ in 0..2 {
            heights = averaged(&heights, reach / 2);
        }

        Track {
            samples: plan
                .iter()
                .zip(&heights)
                .map(|(at, height)| Vec3::new(at.x, *height, at.y))
                .collect(),
            spacing,
            dip: dip.map(|(first, len)| first as f32 * spacing..(first + len) as f32 * spacing),
        }
    }

    pub fn length(&self) -> f32 {
        self.samples.len() as f32 * self.spacing
    }

    /// The stretch whose rails were laid below the sea's surface, if the loop
    /// crosses a sea; its end may lie past [`Track::length`].
    pub fn dip(&self) -> Option<Range<f32>> {
        self.dip.clone()
    }

    /// The top of the rails on the centre line at `distance`.
    pub fn position(&self, distance: f32) -> Vec3 {
        let count = self.samples.len();
        let at = distance.rem_euclid(self.length()) / self.spacing;
        let index = (at as usize).min(count - 1);
        self.samples[index].lerp(self.samples[(index + 1) % count], at - index as f32)
    }

    pub fn frame(&self, distance: f32) -> Frame {
        let reach = self.spacing / 2.0;
        let forward =
            (self.position(distance + reach) - self.position(distance - reach)).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        Frame {
            position: self.position(distance),
            forward,
            right,
            up: right.cross(forward),
        }
    }
}

fn plan(waypoints: &[Vec2]) -> (Vec<Vec2>, f32) {
    let count = waypoints.len();
    let curve: Vec<Vec2> = (0..count)
        .flat_map(|i| {
            let [a, b, c, d] = [0, 1, 2, 3].map(|k| waypoints[(i + count - 1 + k) % count]);
            (0..CURVE_STEPS).map(move |step| {
                let t = step as f32 / CURVE_STEPS as f32;
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            })
        })
        .collect();
    let mut travelled = vec![0.0];
    for i in 0..curve.len() {
        let step = curve[i].distance(curve[(i + 1) % curve.len()]);
        travelled.push(travelled[i] + step);
    }
    let length = travelled[curve.len()];
    let samples = (length / SAMPLE_SPACING).round().max(3.0) as usize;
    let spacing = length / samples as f32;
    let mut segment = 0;
    let plan = (0..samples)
        .map(|i| {
            let at = i as f32 * spacing;
            while travelled[segment + 1] < at {
                segment += 1;
            }
            let along = (at - travelled[segment]) / (travelled[segment + 1] - travelled[segment]);
            curve[segment].lerp(curve[(segment + 1) % curve.len()], along)
        })
        .collect();
    (plan, spacing)
}

fn longest_run(marked: &[bool]) -> Option<(usize, usize)> {
    let count = marked.len();
    let start = marked.iter().position(|m| !m)?;
    let mut longest: Option<(usize, usize)> = None;
    let mut run = 0;
    for step in 1..=count {
        let i = (start + step) % count;
        if marked[i] {
            run += 1;
            if longest.is_none_or(|(_, len)| run > len) {
                longest = Some(((i + count + 1 - run) % count, run));
            }
        } else {
            run = 0;
        }
    }
    longest
}

fn widened(values: &[f32], reach: usize) -> Vec<f32> {
    let count = values.len();
    (0..count)
        .map(|i| {
            (0..=2 * reach)
                .map(|k| values[(i + count * (reach / count + 1) + k - reach) % count])
                .fold(f32::MIN, f32::max)
        })
        .collect()
}

fn averaged(values: &[f32], reach: usize) -> Vec<f32> {
    let count = values.len();
    (0..count)
        .map(|i| {
            (0..=2 * reach)
                .map(|k| values[(i + count * (reach / count + 1) + k - reach) % count])
                .sum::<f32>()
                / (2 * reach + 1) as f32
        })
        .collect()
}

fn limit_grade(heights: &mut [f32], drop: f32) {
    let count = heights.len();
    for step in 0..2 * count {
        let i = step % count;
        heights[i] = heights[i].max(heights[(i + count - 1) % count] - drop);
    }
    for step in (0..2 * count).rev() {
        let i = step % count;
        heights[i] = heights[i].max(heights[(i + 1) % count] - drop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEA_LEVEL: f32 = 20.0;

    const SQUARE: [Vec2; 4] = [
        Vec2::new(200.0, 200.0),
        Vec2::new(200.0, -200.0),
        Vec2::new(-200.0, -200.0),
        Vec2::new(-200.0, 200.0),
    ];

    fn coast(xz: Vec2) -> Column {
        if xz.x > 0.0 {
            Column {
                ground: 6.0,
                water: SEA_LEVEL - 6.0,
            }
        } else {
            Column {
                ground: SEA_LEVEL + 2.0 + 20.0 * (xz.y / 40.0).sin().abs(),
                water: 0.0,
            }
        }
    }

    fn flat(_: Vec2) -> Column {
        Column {
            ground: 10.0,
            water: 0.0,
        }
    }

    fn distances(track: &Track) -> impl Iterator<Item = f32> {
        (0..track.length() as usize).map(|d| d as f32)
    }

    #[test]
    fn the_loop_passes_through_its_waypoints_and_closes() {
        let track = Track::lay(&SQUARE, &flat);
        for waypoint in SQUARE {
            let nearest = distances(&track)
                .map(|d| track.position(d).xz().distance(waypoint))
                .fold(f32::MAX, f32::min);
            assert!(nearest < 1.0, "{waypoint} is {nearest} m off the track");
        }
        let seam = track.position(0.0).distance(track.position(track.length()));
        assert!(seam < 1e-3);
        assert!(
            track
                .position(-1.0)
                .abs_diff_eq(track.position(track.length() - 1.0), 1e-3)
        );
    }

    #[test]
    fn flat_ground_carries_level_rails_just_above_it() {
        let track = Track::lay(&SQUARE, &flat);
        for d in distances(&track) {
            assert!((track.position(d).y - (10.0 + BED_CLEARANCE)).abs() < 1e-3);
        }
        assert!(track.dip().is_none());
    }

    #[test]
    fn rails_stay_above_the_ground_and_within_the_grade() {
        let track = Track::lay(&SQUARE, &coast);
        for d in distances(&track) {
            let here = track.position(d);
            assert!(here.y > coast(here.xz()).ground, "buried at {d}");
            let climbed = (track.position(d + 1.0).y - here.y).abs();
            assert!(climbed <= MAX_GRADE + 1e-3, "grade {climbed} at {d}");
        }
    }

    #[test]
    fn the_sea_crossing_dips_under_the_surface_between_two_bridges() {
        let track = Track::lay(&SQUARE, &coast);
        let dip = track.dip().expect("the loop crosses the sea");
        let middle = track.position((dip.start + dip.end) / 2.0);
        assert!(middle.x > 0.0);
        assert!((middle.y - (SEA_LEVEL - DIP_DEPTH)).abs() < 0.05);
        for end in [dip.start - 80.0, dip.end + 80.0] {
            let bridge = track.position(end);
            assert!(bridge.x > 0.0 && bridge.y > SEA_LEVEL + 1.0);
        }
    }

    #[test]
    fn frames_are_square_and_level_across_the_rails() {
        let track = Track::lay(&SQUARE, &coast);
        for d in distances(&track).step_by(7) {
            let frame = track.frame(d);
            assert!(frame.right.y.abs() < 1e-5);
            assert!(frame.up.y > 0.9);
            assert!(frame.forward.dot(frame.up).abs() < 1e-4);
        }
    }

    #[test]
    fn longest_run_wraps_around_the_end() {
        assert_eq!(
            longest_run(&[true, true, false, true, false, true]),
            Some((5, 3))
        );
        assert_eq!(longest_run(&[false; 4]), None);
        assert_eq!(longest_run(&[true; 4]), None);
    }
}
