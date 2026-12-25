use bevy::prelude::*;

use crate::{
    animation::AnimateTiles,
    bonus::{Bonus, CollectBonuses},
    collision::{Collider, DetectCollisions, PlayerCollisions},
    grass::Grass,
    ice::Ice,
    level::LevelSpriteMovement,
    player::{Player, PlayerFailure, PlayerMovement},
};

pub struct LevelOutcomePlugin;

impl Plugin for LevelOutcomePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LevelStatus>()
            .configure_sets(
                FixedUpdate,
                (
                    GameplayPhase::Movement.run_if(in_progress),
                    GameplayPhase::CheckFailure.run_if(in_progress),
                    GameplayPhase::DetectContacts.run_if(in_progress),
                    GameplayPhase::CheckFatalContacts.run_if(in_progress),
                    GameplayPhase::RespondContacts.run_if(in_progress),
                    GameplayPhase::CheckFinish.run_if(in_progress),
                )
                    .chain(),
            )
            .configure_sets(
                FixedUpdate,
                (PlayerMovement, LevelSpriteMovement, AnimateTiles).in_set(GameplayPhase::Movement),
            )
            .configure_sets(
                FixedUpdate,
                DetectCollisions.in_set(GameplayPhase::DetectContacts),
            )
            .add_systems(
                FixedUpdate,
                (
                    check_failure.in_set(GameplayPhase::CheckFailure),
                    check_fatal_contacts.in_set(GameplayPhase::CheckFatalContacts),
                    check_finish
                        .in_set(GameplayPhase::CheckFinish)
                        .after(CollectBonuses),
                ),
            );
    }
}

#[derive(Component)]
pub(crate) struct Finish;

/// Gameplay only advances while in progress; the countdown and terminal outcomes freeze it
/// without pausing rendering or the HUD.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LevelStatus {
    Countdown,
    #[default]
    InProgress,
    Succeeded,
    Failed(PlayerFailure),
}

impl LevelStatus {
    fn conclude(&mut self, outcome: Self) {
        if *self != Self::InProgress {
            return;
        }
        match outcome {
            Self::Succeeded => info!("Level completed successfully"),
            Self::Failed(PlayerFailure::LeftSlope) => {
                info!("Level unsuccessful: player left the slope");
            }
            Self::Failed(PlayerFailure::PassedEnd) => {
                info!("Level unsuccessful: player passed the end of the slope");
            }
            Self::Failed(PlayerFailure::Collision) => {
                info!("Level unsuccessful: player collided with an obstacle");
            }
            Self::Countdown | Self::InProgress => {
                unreachable!("conclusion requires a terminal outcome")
            }
        }
        *self = outcome;
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum GameplayPhase {
    Movement,
    CheckFailure,
    DetectContacts,
    CheckFatalContacts,
    RespondContacts,
    CheckFinish,
}

fn in_progress(status: Res<LevelStatus>) -> bool {
    *status == LevelStatus::InProgress
}

fn check_failure(players: Query<&Player>, mut status: ResMut<LevelStatus>) {
    if let Some(reason) = players.iter().find_map(Player::failure) {
        status.conclude(LevelStatus::Failed(reason));
    }
}

fn check_fatal_contacts(
    collisions: Res<PlayerCollisions>,
    obstacles: Query<
        (),
        (
            With<Collider>,
            Without<Player>,
            Without<Ice>,
            Without<Grass>,
            Without<Bonus>,
            Without<Finish>,
        ),
    >,
    mut players: Query<&mut Player>,
    mut status: ResMut<LevelStatus>,
) {
    for &(source, target) in &collisions.0 {
        if !obstacles.contains(target) {
            continue;
        }
        let Ok(mut player) = players.get_mut(source) else {
            continue;
        };
        player.fail(PlayerFailure::Collision);
        status.conclude(LevelStatus::Failed(PlayerFailure::Collision));
        return;
    }
}

fn check_finish(
    collisions: Res<PlayerCollisions>,
    players: Query<&Player>,
    finishes: Query<(), With<Finish>>,
    mut status: ResMut<LevelStatus>,
) {
    if collisions.0.iter().any(|&(source, target)| {
        players
            .get(source)
            .is_ok_and(|player| player.failure().is_none())
            && finishes.contains(target)
    }) {
        status.conclude(LevelStatus::Succeeded);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        animation::{AnimationClip, AnimationFrame, TileAnimation, TileAnimationPlugin},
        bonus::{AccelerationCredits, Bonus, BonusPlugin, Lives, Score},
        collision::{Collider, CollisionPlugin, MaskAtlas},
        grass::{Grass, GrassPlugin},
        ice::{Ice, IcePlugin},
        level::{SpriteVelocity, move_level_sprites},
        player::PlayerPlugin,
        score_display::ScoreDisplayPlugin,
    };
    use bevy::{
        asset::RenderAssetUsages,
        render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    };
    use std::{sync::Arc, time::Duration};

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((
                PlayerPlugin,
                TileAnimationPlugin,
                CollisionPlugin,
                BonusPlugin,
                IcePlugin,
                GrassPlugin,
                LevelOutcomePlugin,
                ScoreDisplayPlugin,
            ))
            .add_systems(FixedUpdate, move_level_sprites.in_set(LevelSpriteMovement));
        app.update();
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));
        app
    }

    fn collider(right_pixel: bool) -> Collider {
        let image = Image::new(
            Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            if right_pixel {
                vec![255, 255, 255, 255, 0, 0, 0, 255]
            } else {
                vec![0, 0, 0, 255, 255, 255, 255, 255]
            },
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD,
        );
        Collider(Arc::new(
            MaskAtlas::from_image(&image, &[URect::new(0, 0, 2, 1); 10]).unwrap(),
        ))
    }

    fn sprite(frame: usize) -> Sprite {
        Sprite {
            texture_atlas: Some(TextureAtlas {
                layout: Handle::default(),
                index: frame,
            }),
            custom_size: Some(Vec2::new(2.0, 1.0)),
            ..default()
        }
    }

    fn player(app: &mut App, center: Vec2, frame: usize) -> Entity {
        app.world_mut()
            .spawn((
                Player::from_frame(frame).unwrap(),
                Transform::from_translation(center.extend(0.0)),
                sprite(frame),
                collider(false),
            ))
            .id()
    }

    fn moving_animation(app: &mut App) -> Entity {
        let clip = AnimationClip::new(&[
            AnimationFrame {
                tileid: 0,
                duration: 20,
            },
            AnimationFrame {
                tileid: 1,
                duration: 30,
            },
        ])
        .unwrap();
        app.world_mut()
            .spawn((
                SpriteVelocity {
                    world: Vec2::new(60.0, -30.0),
                    depth_follows_position: true,
                },
                Transform::from_xyz(100.0, 0.0, 0.0),
                sprite(0),
                TileAnimation::new(Arc::new(clip)),
            ))
            .id()
    }

    fn assert_frozen(app: &mut App, player: Entity, moving: Entity, target: Entity) {
        let position = app.world().get::<Transform>(player).unwrap().translation;
        let moving_position = app.world().get::<Transform>(moving).unwrap().translation;
        let target_position = app.world().get::<Transform>(target).unwrap().translation;
        let frame = app
            .world()
            .get::<Sprite>(player)
            .unwrap()
            .texture_atlas
            .clone();
        let moving_frame = app
            .world()
            .get::<Sprite>(moving)
            .unwrap()
            .texture_atlas
            .clone();
        let status = *app.world().resource::<LevelStatus>();
        let transition = app
            .world()
            .get_resource_ref::<LevelStatus>()
            .unwrap()
            .last_changed();
        let contacts = app.world().resource::<PlayerCollisions>().0.clone();
        let late_bonus = app
            .world_mut()
            .spawn((
                Bonus {
                    score: 1000,
                    acceleration: 10,
                    lives: 1,
                },
                Ice,
                Grass,
                collider(false),
                sprite(0),
                Transform::from_translation(position),
            ))
            .id();
        let score = app.world().resource::<Score>().0;
        let credits = app.world().resource::<AccelerationCredits>().0;
        let lives = app.world().resource::<Lives>().0;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        for _ in 0..10 {
            app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(
                app.world().get::<Transform>(player).unwrap().translation,
                position
            );
            assert_eq!(
                app.world().get::<Transform>(moving).unwrap().translation,
                moving_position
            );
            assert_eq!(
                app.world().get::<Transform>(target).unwrap().translation,
                target_position
            );
            assert_eq!(
                app.world().get::<Sprite>(player).unwrap().texture_atlas,
                frame
            );
            assert_eq!(
                app.world().get::<Sprite>(moving).unwrap().texture_atlas,
                moving_frame
            );
            let player = app.world().get::<Player>(player).unwrap();
            assert!(!player.on_ice);
            assert!(!player.on_grass);
            assert_eq!(*app.world().resource::<LevelStatus>(), status);
            assert_eq!(
                app.world()
                    .get_resource_ref::<LevelStatus>()
                    .unwrap()
                    .last_changed(),
                transition
            );
            assert_eq!(app.world().resource::<PlayerCollisions>().0, contacts);
            assert_eq!(app.world().resource::<Score>().0, score);
            assert_eq!(app.world().resource::<AccelerationCredits>().0, credits);
            assert_eq!(app.world().resource::<Lives>().0, lives);
            assert!(app.world().get_entity(late_bonus).is_ok());
            assert!(app.world().get_entity(target).is_ok());
        }
        // HUD updates must remain independent of frozen fixed gameplay.
        app.world_mut().resource_mut::<Score>().0 = 123;
        app.world_mut().run_schedule(Update);
        let mut texts: Vec<_> = app
            .world_mut()
            .query::<&Text2d>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect();
        texts.sort();
        let mut expected = vec!["123".to_owned(), credits.to_string(), lives.to_string()];
        expected.sort();
        assert_eq!(texts, expected);
    }

    #[test]
    fn successful_contact_collects_current_bonus_then_freezes_all_gameplay() {
        let mut app = app();
        let player = player(&mut app, Vec2::ZERO, 7);
        let moving = moving_animation(&mut app);
        let finish = app
            .world_mut()
            .spawn((
                Finish,
                collider(false),
                sprite(0),
                Transform::default(),
                SpriteVelocity {
                    world: Vec2::new(60.0, 0.0),
                    depth_follows_position: true,
                },
            ))
            .id();
        let bonus = app
            .world_mut()
            .spawn((
                Bonus {
                    score: 50,
                    acceleration: 2,
                    lives: 1,
                },
                collider(false),
                sprite(0),
                Transform::from_xyz(1.0, 0.0, 0.0),
            ))
            .id();
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            *app.world().resource::<LevelStatus>(),
            LevelStatus::Succeeded
        );
        assert_eq!(app.world().resource::<Score>().0, 50);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 2);
        assert_eq!(app.world().resource::<Lives>().0, 4);
        assert!(app.world().get_entity(bonus).is_err());
        assert!(
            app.world()
                .resource::<PlayerCollisions>()
                .0
                .contains(&(player, finish))
        );
        assert_frozen(&mut app, player, moving, finish);
    }

    #[test]
    fn both_sides_and_end_fail_before_awarding_bonuses_or_finishing() {
        for (center, frame, movement, reason) in [
            (
                Vec2::new(-20.0, 142.9),
                9,
                Vec2::new(1.0, 2.0 / 3.0),
                PlayerFailure::LeftSlope,
            ),
            (
                Vec2::new(-20.0, -113.9),
                0,
                Vec2::new(-2.0 / 3.0, -1.0),
                PlayerFailure::LeftSlope,
            ),
            (
                Vec2::new(220.0, -176.0),
                7,
                Vec2::X,
                PlayerFailure::PassedEnd,
            ),
        ] {
            let mut app = app();
            let player = player(&mut app, center, frame);
            let moving = moving_animation(&mut app);
            let finish = app
                .world_mut()
                .spawn((
                    Finish,
                    collider(false),
                    sprite(0),
                    Transform::from_translation((center + movement).extend(0.0)),
                ))
                .id();
            let bonus = app
                .world_mut()
                .spawn((
                    Bonus {
                        score: 50,
                        acceleration: 2,
                        lives: 1,
                    },
                    collider(false),
                    sprite(0),
                    Transform::from_translation((center + movement).extend(0.0)),
                ))
                .id();
            // Even stale contacts must not award anything after movement detects failure.
            app.world_mut().resource_mut::<PlayerCollisions>().0 =
                vec![(player, finish), (player, bonus)];
            app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(
                *app.world().resource::<LevelStatus>(),
                LevelStatus::Failed(reason)
            );
            assert_eq!(app.world().resource::<Score>().0, 0);
            assert_eq!(app.world().resource::<AccelerationCredits>().0, 0);
            assert_eq!(app.world().resource::<Lives>().0, 3);
            assert!(app.world().get_entity(bonus).is_ok());
            assert_frozen(&mut app, player, moving, finish);
        }
    }

    #[test]
    fn finish_and_death_require_solid_pixel_contact_not_just_overlapping_bounds() {
        for is_finish in [false, true] {
            let mut app = app();
            let player = player(&mut app, Vec2::ZERO, 7);
            let moving = moving_animation(&mut app);
            let target = app
                .world_mut()
                .spawn((
                    collider(true),
                    sprite(0),
                    Transform::from_xyz(1.0, 0.0, 0.0),
                ))
                .id();
            if is_finish {
                app.world_mut().entity_mut(target).insert(Finish);
            }
            app.world_mut().run_schedule(FixedUpdate);
            assert!(app.world().resource::<PlayerCollisions>().0.is_empty());
            assert_eq!(
                *app.world().resource::<LevelStatus>(),
                LevelStatus::InProgress
            );
            assert_eq!(app.world().get::<Player>(player).unwrap().failure(), None);

            app.world_mut().run_schedule(FixedUpdate);
            assert!(
                app.world()
                    .resource::<PlayerCollisions>()
                    .0
                    .contains(&(player, target))
            );
            let expected = if is_finish {
                LevelStatus::Succeeded
            } else {
                LevelStatus::Failed(PlayerFailure::Collision)
            };
            assert_eq!(*app.world().resource::<LevelStatus>(), expected);
            if !is_finish {
                assert_eq!(
                    app.world().get::<Player>(player).unwrap().failure(),
                    Some(PlayerFailure::Collision),
                );
            }
            assert_frozen(&mut app, player, moving, target);
        }
    }

    #[test]
    fn each_exempt_component_keeps_its_existing_contact_behavior() {
        for category in ["ice", "grass", "bonus", "finish"] {
            let mut app = app();
            let player = player(&mut app, Vec2::ZERO, 7);
            let target = app
                .world_mut()
                .spawn((
                    collider(false),
                    sprite(0),
                    Transform::from_xyz(1.0, 0.0, 0.0),
                ))
                .id();
            match category {
                "ice" => {
                    app.world_mut().entity_mut(target).insert(Ice);
                }
                "grass" => {
                    app.world_mut().entity_mut(target).insert(Grass);
                }
                "bonus" => {
                    app.world_mut().entity_mut(target).insert(Bonus {
                        score: 50,
                        acceleration: 2,
                        lives: 1,
                    });
                }
                "finish" => {
                    app.world_mut().entity_mut(target).insert(Finish);
                }
                _ => unreachable!(),
            }
            app.world_mut().run_schedule(FixedUpdate);
            let player = app.world().get::<Player>(player).unwrap();
            assert_eq!(player.failure(), None);
            assert_eq!(player.on_ice, category == "ice");
            assert_eq!(player.on_grass, category == "grass");
            assert_eq!(
                *app.world().resource::<LevelStatus>(),
                if category == "finish" {
                    LevelStatus::Succeeded
                } else {
                    LevelStatus::InProgress
                },
            );
            if category == "bonus" {
                assert_eq!(app.world().resource::<Score>().0, 50);
                assert_eq!(app.world().resource::<AccelerationCredits>().0, 2);
                assert_eq!(app.world().resource::<Lives>().0, 4);
                assert!(app.world().get_entity(target).is_err());
            } else {
                assert!(app.world().get_entity(target).is_ok());
            }
        }
    }

    #[test]
    fn moving_obstacle_death_overrides_finish_bonuses_and_terrain_in_any_contact_order() {
        for obstacle_first in [false, true] {
            let mut app = app();
            let player = player(&mut app, Vec2::ZERO, 7);
            let moving = moving_animation(&mut app);
            let obstacle = app
                .world_mut()
                .spawn((
                    collider(false),
                    sprite(0),
                    Transform::default(),
                    SpriteVelocity {
                        world: Vec2::new(60.0, 0.0),
                        depth_follows_position: true,
                    },
                ))
                .id();
            let finish = app
                .world_mut()
                .spawn((
                    Finish,
                    collider(false),
                    sprite(0),
                    Transform::from_xyz(1.0, 0.0, 0.0),
                ))
                .id();
            let bonus = app
                .world_mut()
                .spawn((
                    Bonus {
                        score: 50,
                        acceleration: 2,
                        lives: 1,
                    },
                    collider(false),
                    sprite(0),
                    Transform::from_xyz(1.0, 0.0, 0.0),
                ))
                .id();
            app.world_mut().spawn((
                Ice,
                Grass,
                collider(false),
                sprite(0),
                Transform::from_xyz(1.0, 0.0, 0.0),
            ));
            app.add_systems(
                FixedUpdate,
                (move |mut collisions: ResMut<PlayerCollisions>| {
                    collisions.0.sort_by_key(|&(_, target)| target != obstacle);
                    if !obstacle_first {
                        collisions.0.reverse();
                    }
                })
                .after(DetectCollisions)
                .in_set(GameplayPhase::DetectContacts),
            );
            app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(
                *app.world().resource::<LevelStatus>(),
                LevelStatus::Failed(PlayerFailure::Collision),
            );
            assert_eq!(
                app.world().get::<Player>(player).unwrap().failure(),
                Some(PlayerFailure::Collision)
            );
            assert_eq!(app.world().resource::<Score>().0, 0);
            assert_eq!(app.world().resource::<AccelerationCredits>().0, 0);
            assert_eq!(app.world().resource::<Lives>().0, 3);
            assert!(app.world().get_entity(bonus).is_ok());
            let contacts = &app.world().resource::<PlayerCollisions>().0;
            for target in [obstacle, finish, bonus] {
                assert!(contacts.contains(&(player, target)));
            }
            let obstacle_position = app.world().get::<Transform>(obstacle).unwrap().translation;
            assert_frozen(&mut app, player, moving, finish);
            assert_eq!(
                app.world().get::<Transform>(obstacle).unwrap().translation,
                obstacle_position
            );
            assert!(app.world().get_entity(obstacle).is_ok());
        }
    }

    #[test]
    fn fatal_response_ignores_invalid_pairs_and_handles_duplicate_contacts_once() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<PlayerCollisions>()
            .add_plugins(LevelOutcomePlugin);
        let player = app.world_mut().spawn(Player::default()).id();
        let obstacle = app.world_mut().spawn(collider(false)).id();
        let other = app.world_mut().spawn_empty().id();
        let another_player = app
            .world_mut()
            .spawn((Player::default(), collider(false)))
            .id();
        let missing = app.world_mut().spawn(collider(false)).id();
        app.world_mut().despawn(missing);
        app.world_mut().resource_mut::<PlayerCollisions>().0 = vec![
            (player, missing),
            (missing, obstacle),
            (other, obstacle),
            (player, other),
            (player, another_player),
        ];
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            *app.world().resource::<LevelStatus>(),
            LevelStatus::InProgress
        );
        assert_eq!(app.world().get::<Player>(player).unwrap().failure(), None);
        app.world_mut().resource_mut::<PlayerCollisions>().0 =
            vec![(player, obstacle), (player, obstacle)];
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            *app.world().resource::<LevelStatus>(),
            LevelStatus::Failed(PlayerFailure::Collision)
        );
        assert_eq!(
            app.world().get::<Player>(player).unwrap().failure(),
            Some(PlayerFailure::Collision)
        );
        let transition = app
            .world()
            .get_resource_ref::<LevelStatus>()
            .unwrap()
            .last_changed();
        for _ in 0..3 {
            app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(
                app.world()
                    .get_resource_ref::<LevelStatus>()
                    .unwrap()
                    .last_changed(),
                transition
            );
        }
    }

    #[test]
    fn finish_response_ignores_invalid_pairs_and_handles_duplicate_contacts() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<PlayerCollisions>()
            .add_plugins(LevelOutcomePlugin);
        let player = app.world_mut().spawn(Player::default()).id();
        let finish = app.world_mut().spawn(Finish).id();
        let other = app.world_mut().spawn_empty().id();
        let missing = app.world_mut().spawn(Finish).id();
        app.world_mut().despawn(missing);
        app.world_mut().resource_mut::<PlayerCollisions>().0 = vec![
            (player, missing),
            (missing, finish),
            (other, finish),
            (player, other),
        ];
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            *app.world().resource::<LevelStatus>(),
            LevelStatus::InProgress
        );
        app.world_mut().resource_mut::<PlayerCollisions>().0 =
            vec![(player, finish), (player, finish)];
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            *app.world().resource::<LevelStatus>(),
            LevelStatus::Succeeded
        );
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            *app.world().resource::<LevelStatus>(),
            LevelStatus::Succeeded
        );
        assert!(app.world().get_entity(player).is_ok());
        assert!(app.world().get_entity(finish).is_ok());
    }
}
