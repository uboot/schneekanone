use std::sync::Arc;

use bevy::prelude::*;

use crate::{
    animation::AnimateTiles,
    level::LevelSpriteMovement,
    player::{Player, PlayerMovement},
};

pub struct CollisionPlugin;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct DetectCollisions;

impl Plugin for CollisionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerCollisions>().add_systems(
            FixedUpdate,
            detect_collisions
                .in_set(DetectCollisions)
                .after(PlayerMovement)
                .after(LevelSpriteMovement)
                .after(AnimateTiles),
        );
    }
}

/// Current (player, map sprite) overlaps, replaced after movement each fixed tick.
/// Detection has no gameplay effects; touching pixel edges alone does not count.
#[derive(Resource, Default)]
pub(crate) struct PlayerCollisions(pub(crate) Vec<(Entity, Entity)>);

#[derive(Component)]
pub(crate) struct Collider(pub(crate) Arc<MaskAtlas>);

pub(crate) struct MaskAtlas {
    frames: Vec<MaskFrame>,
}

struct MaskFrame {
    size: UVec2,
    pixels: Vec<bool>,
    occupied: Vec<UVec2>,
}

impl MaskAtlas {
    /// Only fully opaque, exactly black pixels belong to a collision mask.
    pub(crate) fn from_image(image: &Image, frames: &[URect]) -> Result<Self, String> {
        let mut masks = Vec::with_capacity(frames.len());
        for (index, rect) in frames.iter().enumerate() {
            if rect.is_empty() || rect.max.x > image.width() || rect.max.y > image.height() {
                return Err(format!("mask frame {index} is outside the image"));
            }
            let size = rect.size();
            let mut pixels = Vec::with_capacity(size.element_product() as usize);
            let mut occupied = Vec::new();
            for y in 0..size.y {
                for x in 0..size.x {
                    let color = image
                        .get_color_at(rect.min.x + x, rect.min.y + y)
                        .map_err(|error| format!("could not read mask frame {index}: {error}"))?
                        .to_srgba();
                    let solid = color.red == 0.0
                        && color.green == 0.0
                        && color.blue == 0.0
                        && color.alpha == 1.0;
                    pixels.push(solid);
                    if solid {
                        occupied.push(UVec2::new(x, y));
                    }
                }
            }
            masks.push(MaskFrame {
                size,
                pixels,
                occupied,
            });
        }
        Ok(Self { frames: masks })
    }

    fn placed<'a>(
        &'a self,
        sprite: &Sprite,
        transform: &Transform,
    ) -> Result<PlacedMask<'a>, String> {
        let index = sprite.texture_atlas.as_ref().map_or(0, |atlas| atlas.index);
        let frame = self
            .frames
            .get(index)
            .ok_or_else(|| format!("no collision mask for sprite frame {index}"))?;
        let size = sprite.custom_size.unwrap_or(frame.size.as_vec2());
        let center = transform.translation.truncate();
        Ok(PlacedMask {
            frame,
            // Work in image coordinates, where Y increases downward.
            origin: Vec2::new(center.x, -center.y) - size / 2.0,
            pixel_size: size / frame.size.as_vec2(),
        })
    }
}

struct PlacedMask<'a> {
    frame: &'a MaskFrame,
    origin: Vec2,
    pixel_size: Vec2,
}

impl PlacedMask<'_> {
    fn bounds(&self) -> Rect {
        Rect::from_corners(
            self.origin,
            self.origin + self.frame.size.as_vec2() * self.pixel_size,
        )
    }

    fn pixel_bounds(&self, pixel: UVec2) -> Rect {
        let min = self.origin + pixel.as_vec2() * self.pixel_size;
        Rect::from_corners(
            min,
            self.origin + (pixel + UVec2::ONE).as_vec2() * self.pixel_size,
        )
    }

    fn overlaps(&self, other: &Self) -> bool {
        if !positive_overlap(self.bounds(), other.bounds()) {
            return false;
        }
        if self.frame.occupied.len() > other.frame.occupied.len() {
            return other.overlaps(self);
        }
        for &pixel in &self.frame.occupied {
            let bounds = self.pixel_bounds(pixel);
            // Include boundary neighbors: inverse scaling can round across a cell edge.
            let min = (((bounds.min - other.origin) / other.pixel_size).floor() - Vec2::ONE)
                .clamp(Vec2::ZERO, other.frame.size.as_vec2())
                .as_uvec2();
            let max = (((bounds.max - other.origin) / other.pixel_size).ceil() + Vec2::ONE)
                .clamp(Vec2::ZERO, other.frame.size.as_vec2())
                .as_uvec2();
            for y in min.y..max.y {
                for x in min.x..max.x {
                    if other.frame.pixels[(y * other.frame.size.x + x) as usize]
                        && positive_overlap(bounds, other.pixel_bounds(UVec2::new(x, y)))
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn positive_overlap(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

fn detect_collisions(
    players: Query<(Entity, &Collider, &Sprite, &Transform), With<Player>>,
    targets: Query<(Entity, &Collider, &Sprite, &Transform), Without<Player>>,
    mut collisions: ResMut<PlayerCollisions>,
) {
    collisions.0.clear();
    for (player, collider, sprite, transform) in &players {
        let mask = match collider.0.placed(sprite, transform) {
            Ok(mask) => mask,
            Err(error) => {
                error!("Could not check collisions for {player}: {error}");
                continue;
            }
        };
        for (target, collider, sprite, transform) in &targets {
            let other = match collider.0.placed(sprite, transform) {
                Ok(mask) => mask,
                Err(error) => {
                    error!("Could not check collisions for {target}: {error}");
                    continue;
                }
            };
            if mask.overlaps(&other) {
                collisions.0.push((player, target));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        asset::RenderAssetUsages,
        render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    };
    use std::time::Duration;

    fn image(size: UVec2, pixels: &[u8]) -> Image {
        Image::new(
            Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels.to_vec(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD,
        )
    }

    fn mask(size: UVec2, occupied: &[UVec2]) -> MaskAtlas {
        let mut bytes = vec![255; size.element_product() as usize * 4];
        for pixel in occupied {
            let index = (pixel.y * size.x + pixel.x) as usize * 4;
            bytes[index..index + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
        MaskAtlas::from_image(
            &image(size, &bytes),
            &[URect::from_corners(UVec2::ZERO, size)],
        )
        .unwrap()
    }

    fn sprite(frame: usize, size: Vec2) -> Sprite {
        Sprite {
            texture_atlas: Some(TextureAtlas {
                layout: Handle::default(),
                index: frame,
            }),
            custom_size: Some(size),
            ..default()
        }
    }

    #[test]
    fn only_fully_opaque_exactly_black_pixels_are_solid() {
        let image = image(
            UVec2::new(7, 1),
            &[
                0, 0, 0, 255, 255, 255, 255, 255, 1, 0, 0, 255, 0, 1, 0, 255, 0, 0, 1, 255, 0, 0,
                0, 0, 0, 0, 0, 254,
            ],
        );
        let atlas = MaskAtlas::from_image(&image, &[URect::new(0, 0, 7, 1)]).unwrap();
        assert_eq!(atlas.frames[0].occupied, vec![UVec2::ZERO]);
        assert_eq!(
            atlas.frames[0].pixels,
            vec![true, false, false, false, false, false, false]
        );
    }

    #[test]
    fn overlapping_bounds_require_occupied_pixel_overlap() {
        let a = mask(UVec2::splat(2), &[UVec2::ZERO]);
        let b = mask(UVec2::splat(2), &[UVec2::ONE]);
        let empty = mask(UVec2::splat(2), &[]);
        let sprite = sprite(0, Vec2::splat(2.0));
        let transform = Transform::default();
        let placed = a.placed(&sprite, &transform).unwrap();
        assert!(!placed.overlaps(&b.placed(&sprite, &transform).unwrap()));
        assert!(!placed.overlaps(&empty.placed(&sprite, &transform).unwrap()));
        assert!(placed.overlaps(&a.placed(&sprite, &transform).unwrap()));
        let far_away = Transform::from_xyz(10.0, 0.0, 0.0);
        assert!(!placed.overlaps(&a.placed(&sprite, &far_away).unwrap()));
    }

    #[test]
    fn fractional_scaled_pixel_areas_overlap_but_touching_edges_do_not() {
        let atlas = mask(UVec2::splat(2), &[UVec2::ZERO]);
        let solid = mask(UVec2::ONE, &[UVec2::ZERO]);
        let placed = atlas
            .placed(
                &sprite(0, Vec2::new(4.0, 6.0)),
                &Transform::from_xyz(-0.25, 0.25, 0.0),
            )
            .unwrap();
        // The occupied top-left source pixel covers X [-2.25, -0.25], Y [0.25, 3.25].
        for (center, expected) in [
            (Vec2::new(-0.5, 0.5), true),
            (Vec2::new(0.25, 0.75), false),
            (Vec2::new(-0.75, -0.25), false),
            (Vec2::new(-0.75, 3.75), false),
            (Vec2::new(-2.75, 0.75), false),
        ] {
            let other = solid
                .placed(
                    &sprite(0, Vec2::ONE),
                    &Transform::from_translation(center.extend(100.0)),
                )
                .unwrap();
            assert_eq!(placed.overlaps(&other), expected, "{center:?}");
            assert_eq!(other.overlaps(&placed), expected, "{center:?}");
        }
    }

    #[test]
    fn fractional_candidate_ranges_match_pixel_area_intersections() {
        let a = mask(UVec2::new(3, 2), &[UVec2::ZERO, UVec2::new(2, 1)]);
        let b = mask(UVec2::new(2, 3), &[UVec2::new(1, 0), UVec2::new(0, 2)]);
        for size in [Vec2::new(0.3, 1.3), Vec2::new(3.3, 2.1), Vec2::splat(2.0)] {
            for center in [Vec2::new(-200.1, 100.3), Vec2::ZERO, Vec2::new(0.1, -0.3)] {
                let placed = a
                    .placed(
                        &sprite(0, size),
                        &Transform::from_translation(center.extend(0.0)),
                    )
                    .unwrap();
                for x in -12..=12 {
                    for y in -12..=12 {
                        let offset = Vec2::new(x as f32 * 0.1, y as f32 * 0.1);
                        let other = b
                            .placed(
                                &sprite(0, size),
                                &Transform::from_translation((center + offset).extend(0.0)),
                            )
                            .unwrap();
                        let expected = placed.frame.occupied.iter().any(|&a| {
                            other.frame.occupied.iter().any(|&b| {
                                positive_overlap(placed.pixel_bounds(a), other.pixel_bounds(b))
                            })
                        });
                        assert_eq!(
                            placed.overlaps(&other),
                            expected,
                            "{size:?} {center:?} {offset:?}"
                        );
                        assert_eq!(
                            other.overlaps(&placed),
                            expected,
                            "{size:?} {center:?} {offset:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn frame_rectangles_and_image_y_orientation_match_displayed_frame() {
        let mut bytes = vec![255; 6 * 4 * 4];
        for (x, y) in [(1, 1), (5, 2)] {
            bytes[(y * 6 + x) * 4..(y * 6 + x) * 4 + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
        let atlas = MaskAtlas::from_image(
            &image(UVec2::new(6, 4), &bytes),
            &[URect::new(1, 1, 3, 3), URect::new(4, 1, 6, 3)],
        )
        .unwrap();
        let solid = mask(UVec2::ONE, &[UVec2::ZERO]);
        for (frame, occupied, empty) in [
            (0, Vec2::new(-0.5, 0.5), Vec2::new(0.5, -0.5)),
            (1, Vec2::new(0.5, -0.5), Vec2::new(-0.5, 0.5)),
        ] {
            let placed = atlas
                .placed(&sprite(frame, Vec2::splat(2.0)), &Transform::default())
                .unwrap();
            for (center, expected) in [(occupied, true), (empty, false)] {
                let other = solid
                    .placed(
                        &sprite(0, Vec2::ONE),
                        &Transform::from_translation(center.extend(0.0)),
                    )
                    .unwrap();
                assert_eq!(placed.overlaps(&other), expected);
            }
        }
        assert!(
            atlas
                .placed(&sprite(2, Vec2::ONE), &Transform::default())
                .is_err()
        );
        assert!(
            MaskAtlas::from_image(
                &image(UVec2::ONE, &[0, 0, 0, 255]),
                &[URect::new(0, 0, 2, 1)]
            )
            .is_err()
        );
    }

    #[test]
    fn fixed_tick_uses_new_position_and_frame_without_affecting_movement() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((crate::player::PlayerPlugin, CollisionPlugin));
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        let mut bytes = vec![255; 10 * 4];
        bytes[6 * 4..7 * 4].copy_from_slice(&[0, 0, 0, 255]);
        let frames: Vec<_> = (0..10).map(|x| URect::new(x, 0, x + 1, 1)).collect();
        let player_mask =
            Arc::new(MaskAtlas::from_image(&image(UVec2::new(10, 1), &bytes), &frames).unwrap());
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Collider(player_mask),
                sprite(5, Vec2::ONE),
                Transform::default(),
            ))
            .id();
        let target_mask = Arc::new(mask(UVec2::ONE, &[UVec2::ZERO]));
        let targets: Vec<_> = (0..2)
            .map(|_| {
                app.world_mut()
                    .spawn((
                        Collider(target_mask.clone()),
                        sprite(0, Vec2::ONE),
                        Transform::from_xyz(4.0, -7.0 / 3.0, 0.0),
                    ))
                    .id()
            })
            .collect();
        for _ in 0..3 {
            app.world_mut().run_schedule(FixedUpdate);
            assert!(app.world().resource::<PlayerCollisions>().0.is_empty());
        }
        app.world_mut().run_schedule(FixedUpdate);
        let pairs = &app.world().resource::<PlayerCollisions>().0;
        assert_eq!(pairs.len(), 2);
        assert!(
            targets
                .iter()
                .all(|&target| pairs.contains(&(player, target)))
        );
        let position = app
            .world()
            .entity(player)
            .get::<Transform>()
            .unwrap()
            .translation;
        assert_eq!(position.x, 4.0);
        assert!((position.y + 7.0 / 3.0).abs() < 0.00001);
        assert_eq!(
            app.world()
                .entity(player)
                .get::<Sprite>()
                .unwrap()
                .texture_atlas
                .as_ref()
                .unwrap()
                .index,
            6
        );

        app.world_mut().despawn(targets[0]);
        app.world_mut()
            .entity_mut(targets[1])
            .get_mut::<Transform>()
            .unwrap()
            .translation
            .x = 100.0;
        app.world_mut().run_schedule(FixedUpdate);
        assert!(app.world().resource::<PlayerCollisions>().0.is_empty());
        app.world_mut()
            .entity_mut(targets[1])
            .get_mut::<Transform>()
            .unwrap()
            .translation = Vec3::new(6.0, -3.0, 0.0);
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            app.world().resource::<PlayerCollisions>().0,
            vec![(player, targets[1])]
        );
        app.world_mut().despawn(player);
        app.world_mut().run_schedule(FixedUpdate);
        assert!(app.world().resource::<PlayerCollisions>().0.is_empty());
    }

    #[test]
    fn grass_contacts_halve_next_ticks_speed_and_restore_it_after_exit() {
        use crate::grass::{Grass, GrassPlugin};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((crate::player::PlayerPlugin, CollisionPlugin, GrassPlugin));
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));
        let bytes = [0, 0, 0, 255].repeat(10);
        let frames: Vec<_> = (0..10).map(|x| URect::new(x, 0, x + 1, 1)).collect();
        let atlas =
            Arc::new(MaskAtlas::from_image(&image(UVec2::new(10, 1), &bytes), &frames).unwrap());
        let player = app
            .world_mut()
            .spawn((
                Player::from_frame(7).unwrap(),
                Collider(atlas),
                sprite(7, Vec2::ONE),
                Transform::default(),
            ))
            .id();
        app.world_mut().spawn((
            Grass,
            Collider(Arc::new(mask(UVec2::ONE, &[UVec2::ZERO]))),
            sprite(0, Vec2::ONE),
            Transform::from_xyz(1.5, 0.0, 0.0),
        ));
        for (x, on_grass) in [
            (1.0, true),
            (1.5, true),
            (2.0, true),
            (2.5, false),
            (3.5, false),
        ] {
            app.world_mut().run_schedule(FixedUpdate);
            let entity = app.world().entity(player);
            let position = entity.get::<Transform>().unwrap().translation.truncate();
            assert_eq!(position, Vec2::new(x, 0.0));
            assert_eq!(entity.get::<Player>().unwrap().on_grass, on_grass);
            assert_eq!(
                entity
                    .get::<Sprite>()
                    .unwrap()
                    .texture_atlas
                    .as_ref()
                    .unwrap()
                    .index,
                7
            );
        }
    }

    #[test]
    fn grass_requires_mask_overlap_and_does_not_stack_across_patches() {
        use crate::{
            grass::{Grass, GrassPlugin},
            ice::{Ice, IcePlugin},
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins((CollisionPlugin, GrassPlugin, IcePlugin));
        let solid = Arc::new(mask(UVec2::splat(2), &[UVec2::ZERO]));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Collider(solid.clone()),
                sprite(0, Vec2::splat(2.0)),
                Transform::default(),
            ))
            .id();
        let other_player = app.world_mut().spawn(Player::default()).id();
        app.world_mut().spawn((
            Grass,
            Collider(Arc::new(mask(UVec2::splat(2), &[UVec2::ONE]))),
            sprite(0, Vec2::splat(2.0)),
            Transform::default(),
        ));
        app.world_mut().spawn((
            Ice,
            Collider(solid.clone()),
            sprite(0, Vec2::splat(2.0)),
            Transform::default(),
        ));
        app.world_mut().run_schedule(FixedUpdate);
        assert!(!app.world().entity(player).get::<Player>().unwrap().on_grass);
        assert!(app.world().entity(player).get::<Player>().unwrap().on_ice);
        let patches: Vec<_> = (0..2)
            .map(|_| {
                app.world_mut()
                    .spawn((
                        Grass,
                        Collider(solid.clone()),
                        sprite(0, Vec2::splat(2.0)),
                        Transform::default(),
                    ))
                    .id()
            })
            .collect();
        app.world_mut().run_schedule(FixedUpdate);
        assert!(app.world().entity(player).get::<Player>().unwrap().on_grass);
        assert!(app.world().entity(player).get::<Player>().unwrap().on_ice);
        assert!(
            !app.world()
                .entity(other_player)
                .get::<Player>()
                .unwrap()
                .on_grass
        );
        app.world_mut().despawn(patches[0]);
        app.world_mut().run_schedule(FixedUpdate);
        assert!(app.world().entity(player).get::<Player>().unwrap().on_grass);
        app.world_mut().despawn(patches[1]);
        app.world_mut().run_schedule(FixedUpdate);
        assert!(!app.world().entity(player).get::<Player>().unwrap().on_grass);
        assert!(app.world().entity(player).get::<Player>().unwrap().on_ice);
    }

    #[test]
    fn ice_contacts_change_next_tick_travel_and_restore_it_after_exit() {
        use crate::ice::{Ice, IcePlugin};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((crate::player::PlayerPlugin, CollisionPlugin, IcePlugin));
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));
        let bytes = [0, 0, 0, 255].repeat(10);
        let frames: Vec<_> = (0..10).map(|x| URect::new(x, 0, x + 1, 1)).collect();
        let atlas =
            Arc::new(MaskAtlas::from_image(&image(UVec2::new(10, 1), &bytes), &frames).unwrap());
        let player = app
            .world_mut()
            .spawn((
                Player::from_frame(7).unwrap(),
                Collider(atlas),
                sprite(7, Vec2::ONE),
                Transform::default(),
            ))
            .id();
        app.world_mut().spawn((
            Ice,
            Collider(Arc::new(mask(UVec2::ONE, &[UVec2::ZERO]))),
            sprite(0, Vec2::ONE),
            Transform::from_xyz(1.5, 0.0, 0.0),
        ));
        for (x, y, on_ice) in [
            (1.0, 0.0, true),
            (2.0, -2.0 / 3.0, true),
            (3.0, -4.0 / 3.0, false),
            (4.0, -4.0 / 3.0, false),
        ] {
            app.world_mut().run_schedule(FixedUpdate);
            let entity = app.world().entity(player);
            let position = entity.get::<Transform>().unwrap().translation.truncate();
            assert!((position - Vec2::new(x, y)).length() < 0.00001);
            assert_eq!(entity.get::<Player>().unwrap().on_ice, on_ice);
            assert_eq!(
                entity
                    .get::<Sprite>()
                    .unwrap()
                    .texture_atlas
                    .as_ref()
                    .unwrap()
                    .index,
                7
            );
        }
    }

    #[test]
    fn ice_requires_mask_contact_and_survives_multiple_contacts_until_removed() {
        use crate::ice::{Ice, IcePlugin};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins((CollisionPlugin, IcePlugin));
        let solid = Arc::new(mask(UVec2::splat(2), &[UVec2::ZERO]));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Collider(solid.clone()),
                sprite(0, Vec2::splat(2.0)),
                Transform::default(),
            ))
            .id();
        let other_player = app.world_mut().spawn(Player::default()).id();
        app.world_mut().spawn((
            Ice,
            Collider(Arc::new(mask(UVec2::splat(2), &[UVec2::ONE]))),
            sprite(0, Vec2::splat(2.0)),
            Transform::default(),
        ));
        app.world_mut().spawn((
            Collider(solid.clone()),
            sprite(0, Vec2::splat(2.0)),
            Transform::default(),
        ));
        app.world_mut().run_schedule(FixedUpdate);
        assert!(!app.world().entity(player).get::<Player>().unwrap().on_ice);
        let targets: Vec<_> = (0..2)
            .map(|_| {
                app.world_mut()
                    .spawn((
                        Ice,
                        Collider(solid.clone()),
                        sprite(0, Vec2::splat(2.0)),
                        Transform::default(),
                    ))
                    .id()
            })
            .collect();
        app.world_mut().run_schedule(FixedUpdate);
        assert!(app.world().entity(player).get::<Player>().unwrap().on_ice);
        assert!(
            !app.world()
                .entity(other_player)
                .get::<Player>()
                .unwrap()
                .on_ice
        );
        app.world_mut().despawn(targets[0]);
        app.world_mut().run_schedule(FixedUpdate);
        assert!(app.world().entity(player).get::<Player>().unwrap().on_ice);
        app.world_mut().despawn(targets[1]);
        app.world_mut().run_schedule(FixedUpdate);
        assert!(!app.world().entity(player).get::<Player>().unwrap().on_ice);
    }

    #[test]
    fn movement_collision_collects_bonus_in_the_same_tick() {
        use crate::bonus::{AccelerationCredits, Bonus, BonusPlugin, Lives, Score};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((crate::player::PlayerPlugin, CollisionPlugin, BonusPlugin));
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));

        let bytes = vec![0, 0, 0, 255].repeat(10);
        let frames: Vec<_> = (0..10).map(|x| URect::new(x, 0, x + 1, 1)).collect();
        let player_mask =
            Arc::new(MaskAtlas::from_image(&image(UVec2::new(10, 1), &bytes), &frames).unwrap());
        let player = app
            .world_mut()
            .spawn((
                Player::from_frame(7).unwrap(),
                Collider(player_mask),
                sprite(7, Vec2::ONE),
                Transform::default(),
            ))
            .id();
        let solid = Arc::new(mask(UVec2::ONE, &[UVec2::ZERO]));
        let target = app
            .world_mut()
            .spawn((
                Bonus {
                    score: 123,
                    acceleration: 10,
                    lives: 1,
                },
                Collider(solid.clone()),
                sprite(0, Vec2::ONE),
                Transform::from_xyz(1.5, 0.0, 0.0),
            ))
            .id();
        let other = app
            .world_mut()
            .spawn((
                Collider(solid),
                sprite(0, Vec2::ONE),
                Transform::from_xyz(1.5, 0.0, 0.0),
            ))
            .id();
        let no_pixel_overlap = app
            .world_mut()
            .spawn((
                Bonus {
                    score: 999,
                    acceleration: 0,
                    lives: 0,
                },
                Collider(Arc::new(mask(UVec2::ONE, &[]))),
                sprite(0, Vec2::ONE),
                Transform::from_xyz(1.5, 0.0, 0.0),
            ))
            .id();

        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Score>().0, 123);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 10);
        assert_eq!(app.world().resource::<Lives>().0, 4);
        assert!(app.world().get_entity(target).is_err());
        assert!(app.world().get_entity(other).is_ok());
        assert!(app.world().get_entity(no_pixel_overlap).is_ok());
        assert_eq!(
            app.world()
                .entity(player)
                .get::<Transform>()
                .unwrap()
                .translation
                .x,
            1.0
        );
        assert!(
            app.world()
                .resource::<PlayerCollisions>()
                .0
                .contains(&(player, target))
        );

        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Score>().0, 123);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 10);
        assert_eq!(app.world().resource::<Lives>().0, 4);
        assert_eq!(
            app.world()
                .entity(player)
                .get::<Transform>()
                .unwrap()
                .translation
                .x,
            2.0
        );
    }

    #[test]
    fn moving_level_sprite_collides_and_collects_bonus_in_same_tick() {
        use crate::{
            bonus::{Bonus, BonusPlugin, Score},
            level::{SpriteVelocity, move_level_sprites},
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins((CollisionPlugin, BonusPlugin))
            .add_systems(FixedUpdate, move_level_sprites.in_set(LevelSpriteMovement));
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));
        let solid = Arc::new(mask(UVec2::ONE, &[UVec2::ZERO]));
        let player = app
            .world_mut()
            .spawn((
                Player::from_frame(0).unwrap(),
                Collider(solid.clone()),
                sprite(0, Vec2::ONE),
                Transform::default(),
            ))
            .id();
        let target = app
            .world_mut()
            .spawn((
                Bonus {
                    score: 123,
                    acceleration: 10,
                    lives: 1,
                },
                Collider(solid),
                sprite(0, Vec2::ONE),
                Transform::from_xyz(1.5, 0.0, 0.0),
                SpriteVelocity {
                    world: Vec2::new(-60.0, 0.0),
                    depth_follows_position: true,
                },
            ))
            .id();

        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Score>().0, 123);
        assert!(app.world().get_entity(target).is_err());
        assert!(
            app.world()
                .resource::<PlayerCollisions>()
                .0
                .contains(&(player, target))
        );
    }

    #[test]
    fn animated_frame_updates_collision_in_the_same_fixed_tick() {
        use crate::animation::{AnimationClip, AnimationFrame, TileAnimation, TileAnimationPlugin};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins((TileAnimationPlugin, CollisionPlugin));
        let solid = Arc::new(mask(UVec2::ONE, &[UVec2::ZERO]));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Collider(solid),
                sprite(0, Vec2::ONE),
                Transform::default(),
            ))
            .id();
        let image = image(UVec2::new(2, 1), &[255, 255, 255, 255, 0, 0, 0, 255]);
        let target_mask = Arc::new(
            MaskAtlas::from_image(&image, &[URect::new(0, 0, 1, 1), URect::new(1, 0, 2, 1)])
                .unwrap(),
        );
        let clip = Arc::new(
            AnimationClip::new(&[
                AnimationFrame {
                    tileid: 0,
                    duration: 100,
                },
                AnimationFrame {
                    tileid: 1,
                    duration: 100,
                },
            ])
            .unwrap(),
        );
        let target = app
            .world_mut()
            .spawn((
                Collider(target_mask),
                sprite(0, Vec2::ONE),
                Transform::default(),
                TileAnimation::new(clip),
            ))
            .id();
        for (expected_frame, overlaps) in [(0, false), (1, true), (1, true), (0, false)] {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(Duration::from_millis(50));
            app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(
                app.world()
                    .entity(target)
                    .get::<Sprite>()
                    .unwrap()
                    .texture_atlas
                    .as_ref()
                    .unwrap()
                    .index,
                expected_frame
            );
            let pairs = &app.world().resource::<PlayerCollisions>().0;
            assert_eq!(pairs.contains(&(player, target)), overlaps);
        }
    }
}
