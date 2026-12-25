mod animation;
mod bonus;
mod collision;
mod countdown;
mod death;
mod grass;
mod ice;
mod level;
mod level_outcome;
mod overlay;
mod player;
mod progression;
mod score_display;

use bevy::{
    camera::{ScalingMode, Viewport},
    prelude::*,
    window::PrimaryWindow,
};

const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 480.0;

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(ImagePlugin::default_nearest())
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Schneekanone".into(),
                        resolution: (WIDTH as u32, HEIGHT as u32).into(),
                        ..default()
                    }),
                    ..default()
                }),
        )
        .insert_resource(ClearColor(Color::BLACK))
        .add_plugins((
            animation::TileAnimationPlugin,
            level::LevelPlugin,
            player::PlayerPlugin,
            collision::CollisionPlugin,
            ice::IcePlugin,
            grass::GrassPlugin,
            bonus::BonusPlugin,
            level_outcome::LevelOutcomePlugin,
            score_display::ScoreDisplayPlugin,
            overlay::OverlayPlugin,
            countdown::CountdownPlugin,
            death::DeathPlugin,
            progression::ProgressionPlugin,
        ))
        .add_systems(Startup, (setup_camera, set_game_speed))
        .add_systems(Update, fit_viewport)
        .run();
}

fn set_game_speed(mut time: ResMut<Time<Virtual>>) {
    time.set_relative_speed(1.0);
}

#[derive(Component)]
struct GameCamera;

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: HEIGHT,
            },
            ..OrthographicProjection::default_2d()
        }),
        GameCamera,
    ));
}

fn fit_viewport(
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<&mut Camera, With<GameCamera>>,
) {
    let size = window.resolution.physical_size();
    if size.x == 0 || size.y == 0 {
        return;
    }
    let width = size.x.min(size.y.saturating_mul(4) / 3).max(1);
    let height = size.y.min(size.x.saturating_mul(3) / 4).max(1);
    let viewport_size = UVec2::new(width, height);
    let position = (size - viewport_size) / 2;
    if camera.viewport.as_ref().is_none_or(|viewport| {
        viewport.physical_position != position || viewport.physical_size != viewport_size
    }) {
        camera.viewport = Some(Viewport {
            physical_position: position,
            physical_size: viewport_size,
            ..default()
        });
    }
}

fn tiled_center(x: f32, bottom: f32, width: f32, height: f32) -> Vec2 {
    Vec2::new(
        x + width / 2.0 - WIDTH / 2.0,
        HEIGHT / 2.0 - bottom + height / 2.0,
    )
}

fn sprite_depth(center: Vec2) -> f32 {
    let x = center.x + WIDTH / 2.0;
    let y = HEIGHT / 2.0 - center.y;
    (x / 3.0 + 2.0 * y) / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_tiled_bottom_left_to_world_center() {
        assert_eq!(tiled_center(0.0, 480.0, 640.0, 480.0), Vec2::ZERO);
        assert_eq!(
            tiled_center(50.0, 84.0, 35.0, 64.0),
            Vec2::new(-252.5, 188.0)
        );
    }

    #[test]
    fn slope_depth_increases_downhill() {
        assert!(sprite_depth(Vec2::new(1.0, 0.0)) > sprite_depth(Vec2::ZERO));
        assert!(sprite_depth(Vec2::new(0.0, -1.0)) > sprite_depth(Vec2::ZERO));
    }
}
