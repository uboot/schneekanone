use bevy::prelude::*;

use crate::{HEIGHT, WIDTH, sprite_depth};

const SIMULATION_HZ: f64 = 60.0;
const PLAYER_SPEED: f32 = 60.0;
const TURN_DELAY_TICKS: u8 = 3;
const DIRECTIONS: [Vec2; 10] = [
    Vec2::new(-2.0, 3.0),
    Vec2::new(-1.0, 3.0),
    Vec2::new(0.0, 1.0),
    Vec2::new(1.0, 3.0),
    Vec2::new(1.0, 1.0),
    Vec2::new(3.0, 2.0),
    Vec2::new(3.0, 1.0),
    Vec2::new(1.0, 0.0),
    Vec2::new(3.0, -1.0),
    Vec2::new(3.0, -2.0),
];

pub struct PlayerPlugin;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PlayerMovement;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(SIMULATION_HZ))
            .add_systems(FixedUpdate, move_player.in_set(PlayerMovement));
    }
}

#[derive(Component)]
pub(crate) struct Player {
    direction: usize,
    turn_countdown: u8,
    failure: Option<PlayerFailure>,
    pub(crate) on_ice: bool,
    pub(crate) on_grass: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            direction: 5,
            turn_countdown: TURN_DELAY_TICKS,
            failure: None,
            on_ice: false,
            on_grass: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerFailure {
    LeftSlope,
    PassedEnd,
    Collision,
}

impl Player {
    pub(crate) fn failure(&self) -> Option<PlayerFailure> {
        self.failure
    }

    pub(crate) fn fail(&mut self, reason: PlayerFailure) {
        self.failure.get_or_insert(reason);
    }

    pub(crate) fn from_frame(frame: usize) -> Option<Self> {
        (frame < DIRECTIONS.len()).then_some(Self {
            direction: frame,
            ..default()
        })
    }

    fn update(&mut self, left: bool, right: bool, delta: f32) -> Vec2 {
        let next = if left && self.direction > 0 {
            Some(self.direction - 1)
        } else if !left && right && self.direction + 1 < DIRECTIONS.len() {
            Some(self.direction + 1)
        } else {
            None
        };
        if let Some(next) = next {
            if self.turn_countdown == 0 {
                self.direction = next;
                self.turn_countdown = TURN_DELAY_TICKS;
            } else {
                self.turn_countdown -= 1;
            }
        }
        // Ice changes travel, not the facing frame (legacy CPlayer::UpdateMove).
        let travel_direction = if self.on_ice {
            match self.direction {
                0 => 4,
                9 => 6,
                _ => 5,
            }
        } else {
            self.direction
        };
        let direction = DIRECTIONS[travel_direction];
        let steps = direction.x.abs().max(direction.y.abs());
        let speed = if self.on_grass {
            PLAYER_SPEED * 0.5
        } else {
            PLAYER_SPEED
        };
        Vec2::new(direction.x, -direction.y) * (speed * delta / steps)
    }
}

fn outside_slope(center: Vec2) -> bool {
    let h = center.x + WIDTH / 2.0;
    let v = HEIGHT / 2.0 - center.y;
    let slope_x = v - 2.0 * h / 3.0;
    !(-103.0..=154.0).contains(&slope_x)
}

fn past_end_of_slope(center: Vec2) -> bool {
    let h = center.x + WIDTH / 2.0;
    let v = HEIGHT / 2.0 - center.y;
    h + v - 1.0 > 955.0
}

fn move_player(
    input: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Fixed>>,
    mut players: Query<(&mut Player, &mut Transform, &mut Sprite)>,
) {
    for (mut player, mut transform, mut sprite) in &mut players {
        if player.failure.is_some() {
            continue;
        }
        let movement = player.update(
            input.pressed(KeyCode::ArrowLeft),
            input.pressed(KeyCode::ArrowRight),
            time.delta_secs(),
        );
        transform.translation.x += movement.x;
        transform.translation.y += movement.y;
        transform.translation.z = sprite_depth(transform.translation.truncate());
        if let Some(atlas) = &mut sprite.texture_atlas {
            atlas.index = player.direction;
        }
        let center = transform.translation.truncate();
        if outside_slope(center) {
            player.fail(PlayerFailure::LeftSlope);
        } else if past_end_of_slope(center) {
            player.fail(PlayerFailure::PassedEnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn moves_downhill_without_input() {
        let mut player = Player::default();
        let displacement = player.update(false, false, 1.0);
        assert_eq!(displacement, Vec2::new(60.0, -40.0));
        assert_eq!(player.direction, 5);
    }

    #[test]
    fn grass_halves_speed_without_affecting_steering_or_ice_travel() {
        for on_ice in [false, true] {
            for frame in 0..DIRECTIONS.len() {
                let mut normal = Player::from_frame(frame).unwrap();
                normal.on_ice = on_ice;
                let mut grass = Player::from_frame(frame).unwrap();
                grass.on_ice = on_ice;
                grass.on_grass = true;
                for tick in 0..12 {
                    let left = tick < 6;
                    let right = !left;
                    let expected = normal.update(left, right, 1.0 / 60.0) * 0.5;
                    assert_eq!(grass.update(left, right, 1.0 / 60.0), expected);
                    assert_eq!(grass.direction, normal.direction);
                    assert_eq!(grass.turn_countdown, normal.turn_countdown);
                }
                grass.on_grass = false;
                assert_eq!(
                    grass.update(false, false, 1.0 / 60.0),
                    normal.update(false, false, 1.0 / 60.0),
                );
            }
        }
    }

    #[test]
    fn ice_overrides_travel_for_all_facings_and_restores_normal_movement() {
        for frame in 0..DIRECTIONS.len() {
            let mut player = Player::from_frame(frame).unwrap();
            player.on_ice = true;
            let expected = match frame {
                0 => Vec2::new(1.0, -1.0),
                9 => Vec2::new(1.0, -1.0 / 3.0),
                _ => Vec2::new(1.0, -2.0 / 3.0),
            };
            assert!((player.update(false, false, 1.0 / 60.0) - expected).length() < 0.00001);
            assert_eq!(player.direction, frame);
            player.on_ice = false;
            let mut normal = Player::from_frame(frame).unwrap();
            assert_eq!(
                player.update(false, false, 1.0 / 60.0),
                normal.update(false, false, 1.0 / 60.0)
            );
        }
    }

    #[test]
    fn steering_on_ice_preserves_cadence_facing_and_dead_player_stopping() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(PlayerPlugin);
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / SIMULATION_HZ));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        let player = app
            .world_mut()
            .spawn((
                Player {
                    on_ice: true,
                    ..default()
                },
                Transform::default(),
                Sprite::from_atlas_image(
                    Handle::default(),
                    TextureAtlas {
                        layout: Handle::default(),
                        index: 5,
                    },
                ),
            ))
            .id();
        for tick in 1..=4 {
            app.world_mut().run_schedule(FixedUpdate);
            let entity = app.world().entity(player);
            let frame = if tick == 4 { 6 } else { 5 };
            assert_eq!(
                entity
                    .get::<Sprite>()
                    .unwrap()
                    .texture_atlas
                    .as_ref()
                    .unwrap()
                    .index,
                frame
            );
            assert_eq!(entity.get::<Player>().unwrap().direction, frame);
            let position = entity.get::<Transform>().unwrap().translation;
            assert!((position.x - tick as f32).abs() < 0.00001);
            assert!((position.y + tick as f32 * 2.0 / 3.0).abs() < 0.00001);
        }
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Player>()
            .unwrap()
            .failure = Some(PlayerFailure::LeftSlope);
        let stopped = app
            .world()
            .entity(player)
            .get::<Transform>()
            .unwrap()
            .translation;
        for _ in 0..8 {
            app.world_mut().run_schedule(FixedUpdate);
        }
        let entity = app.world().entity(player);
        assert_eq!(entity.get::<Transform>().unwrap().translation, stopped);
        assert_eq!(entity.get::<Player>().unwrap().direction, 6);
    }

    #[test]
    fn steering_waits_four_ticks_and_stays_within_atlas() {
        let mut player = Player::default();
        for _ in 0..3 {
            player.update(true, false, 1.0 / 60.0);
        }
        assert_eq!(player.direction, 5);
        player.update(true, false, 1.0 / 60.0);
        assert_eq!(player.direction, 4);
        for _ in 0..100 {
            player.update(true, false, 1.0 / 60.0);
        }
        assert_eq!(player.direction, 0);
        for _ in 0..100 {
            player.update(false, true, 1.0 / 60.0);
        }
        assert_eq!(player.direction, 9);
    }

    #[test]
    fn simultaneous_input_prefers_left() {
        let mut player = Player::default();
        for _ in 0..4 {
            player.update(true, true, 1.0 / 60.0);
        }
        assert_eq!(player.direction, 4);
    }

    #[test]
    fn slope_boundaries_are_inclusive() {
        // Screen coordinates (300, 97) and (300, 354) lie on the two edges.
        assert!(!outside_slope(Vec2::new(-20.0, 143.0)));
        assert!(!outside_slope(Vec2::new(-20.0, -114.0)));
        assert!(outside_slope(Vec2::new(-20.0, 143.1)));
        assert!(outside_slope(Vec2::new(-20.0, -114.1)));
        assert!(!outside_slope(Vec2::new(-20.0, 142.9)));
        assert!(!outside_slope(Vec2::new(-20.0, -113.9)));
    }

    #[test]
    fn end_of_slope_requires_passing_the_threshold() {
        assert!(!past_end_of_slope(Vec2::new(220.0, -175.9)));
        assert!(!past_end_of_slope(Vec2::new(220.0, -176.0)));
        assert!(past_end_of_slope(Vec2::new(220.0, -176.1)));
    }

    #[test]
    fn crossing_end_of_slope_anywhere_stops_the_player() {
        for v in [356.0, 416.0, 466.0] {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .init_resource::<ButtonInput<KeyCode>>()
                .add_plugins(PlayerPlugin);
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(Duration::from_secs_f64(1.0 / SIMULATION_HZ));
            let center = Vec2::new(955.0 - v - WIDTH / 2.0, HEIGHT / 2.0 - v);
            assert!(!outside_slope(center));
            let player = app
                .world_mut()
                .spawn((
                    Player::from_frame(7).unwrap(),
                    Transform::from_translation(center.extend(sprite_depth(center))),
                    Sprite::default(),
                ))
                .id();

            app.world_mut().run_schedule(FixedUpdate);
            assert!(
                app.world()
                    .entity(player)
                    .get::<Player>()
                    .unwrap()
                    .failure
                    .is_none()
            );

            app.world_mut().run_schedule(FixedUpdate);
            let entity = app.world().entity(player);
            assert_eq!(
                entity.get::<Player>().unwrap().failure,
                Some(PlayerFailure::PassedEnd)
            );
            let stopped = entity.get::<Transform>().unwrap().translation;
            assert!(!outside_slope(stopped.truncate()));
            assert!(past_end_of_slope(stopped.truncate()));

            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::ArrowRight);
            for _ in 0..10 {
                app.world_mut().run_schedule(FixedUpdate);
            }
            let entity = app.world().entity(player);
            assert_eq!(
                entity.get::<Player>().unwrap().failure,
                Some(PlayerFailure::PassedEnd)
            );
            assert_eq!(entity.get::<Player>().unwrap().direction, 7);
            assert_eq!(entity.get::<Transform>().unwrap().translation, stopped);
        }
    }

    #[test]
    fn crossing_either_boundary_stops_the_player() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(PlayerPlugin);
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / SIMULATION_HZ));

        let mut players = Vec::new();
        for (center, direction) in [(Vec2::new(-20.0, 142.9), 9), (Vec2::new(-20.0, -113.9), 0)] {
            assert!(!outside_slope(center));
            players.push(
                app.world_mut()
                    .spawn((
                        Player {
                            direction,
                            ..default()
                        },
                        Transform::from_translation(center.extend(0.0)),
                        Sprite::default(),
                    ))
                    .id(),
            );
        }

        app.world_mut().run_schedule(FixedUpdate);
        let stopped: Vec<_> = players
            .iter()
            .map(|&id| {
                let entity = app.world().entity(id);
                assert_eq!(
                    entity.get::<Player>().unwrap().failure,
                    Some(PlayerFailure::LeftSlope)
                );
                let translation = entity.get::<Transform>().unwrap().translation;
                assert!(outside_slope(translation.truncate()));
                (translation, entity.get::<Player>().unwrap().direction)
            })
            .collect();

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowLeft);
        for _ in 0..10 {
            app.world_mut().run_schedule(FixedUpdate);
        }
        for (&id, (translation, direction)) in players.iter().zip(stopped) {
            let entity = app.world().entity(id);
            assert_eq!(
                entity.get::<Player>().unwrap().failure,
                Some(PlayerFailure::LeftSlope)
            );
            assert_eq!(entity.get::<Player>().unwrap().direction, direction);
            assert_eq!(entity.get::<Transform>().unwrap().translation, translation);
        }
    }

    #[test]
    fn fixed_update_moves_and_changes_the_sprite_frame() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(PlayerPlugin);
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / SIMULATION_HZ));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Transform::default(),
                Sprite::from_atlas_image(
                    Handle::default(),
                    TextureAtlas {
                        layout: Handle::default(),
                        index: 5,
                    },
                ),
            ))
            .id();

        for _ in 0..4 {
            app.world_mut().run_schedule(FixedUpdate);
        }

        let entity = app.world().entity(player);
        assert_eq!(entity.get::<Player>().unwrap().direction, 6);
        assert_eq!(
            entity
                .get::<Sprite>()
                .unwrap()
                .texture_atlas
                .as_ref()
                .unwrap()
                .index,
            6
        );
        assert!(entity.get::<Transform>().unwrap().translation.x > 0.0);
        assert!(entity.get::<Transform>().unwrap().translation.y < 0.0);
    }
}
