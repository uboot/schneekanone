use std::sync::Arc;

use bevy::prelude::*;
use serde::Deserialize;

pub struct TileAnimationPlugin;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AnimateTiles;

impl Plugin for TileAnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, animate_tiles.in_set(AnimateTiles));
    }
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct AnimationFrame {
    pub(crate) tileid: u32,
    pub(crate) duration: u32,
}

pub(crate) struct AnimationClip {
    frames: Vec<AnimationFrame>,
    duration_nanos: u128,
}

impl AnimationClip {
    pub(crate) fn new(frames: &[AnimationFrame]) -> Result<Self, String> {
        if frames.is_empty() {
            return Err("animation has no frames".into());
        }
        let mut duration_nanos = 0u128;
        for frame in frames {
            if frame.duration == 0 {
                return Err("animation frame duration must be positive".into());
            }
            duration_nanos = duration_nanos
                .checked_add(u128::from(frame.duration) * 1_000_000)
                .ok_or("animation duration is too long")?;
        }
        Ok(Self {
            frames: frames.to_vec(),
            duration_nanos,
        })
    }

    pub(crate) fn first_frame(&self) -> usize {
        self.frames[0].tileid as usize
    }
}

#[derive(Component)]
pub(crate) struct TileAnimation {
    clip: Arc<AnimationClip>,
    elapsed_nanos: u128,
}

impl TileAnimation {
    pub(crate) fn new(clip: Arc<AnimationClip>) -> Self {
        Self {
            clip,
            elapsed_nanos: 0,
        }
    }

    fn advance(&mut self, delta_nanos: u128) -> usize {
        let remaining = self.clip.duration_nanos - self.elapsed_nanos;
        let delta = delta_nanos % self.clip.duration_nanos;
        self.elapsed_nanos = if delta >= remaining {
            delta - remaining
        } else {
            self.elapsed_nanos + delta
        };
        let mut position = self.elapsed_nanos;
        for frame in &self.clip.frames {
            let duration = u128::from(frame.duration) * 1_000_000;
            if position < duration {
                return frame.tileid as usize;
            }
            position -= duration;
        }
        unreachable!("validated animation has a frame for every position")
    }
}

fn animate_tiles(time: Res<Time<Fixed>>, mut sprites: Query<(&mut TileAnimation, &mut Sprite)>) {
    for (mut animation, mut sprite) in &mut sprites {
        let frame = animation.advance(time.delta().as_nanos());
        if let Some(atlas) = &mut sprite.texture_atlas {
            atlas.index = frame;
        } else {
            error!("Animated tile is missing its texture atlas");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advances_variable_frames_across_boundaries_and_loops() {
        let clip = Arc::new(
            AnimationClip::new(&[
                AnimationFrame {
                    tileid: 5,
                    duration: 100,
                },
                AnimationFrame {
                    tileid: 3,
                    duration: 250,
                },
            ])
            .unwrap(),
        );
        let mut animation = TileAnimation::new(clip.clone());
        let mut other = TileAnimation::new(clip);
        assert_eq!(animation.advance(99_000_000), 5);
        assert_eq!(animation.advance(1_000_000), 3);
        assert_eq!(animation.advance(249_000_000), 3);
        assert_eq!(animation.advance(1_000_000), 5);
        assert_eq!(animation.advance(7_000_100_000_000), 3);
        assert_eq!(other.advance(0), 5);
    }
}
