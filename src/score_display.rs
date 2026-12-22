use bevy::{prelude::*, sprite::Anchor};

use crate::{
    HEIGHT, WIDTH,
    bonus::{AccelerationCredits, Lives, Score},
};

pub struct ScoreDisplayPlugin;

impl Plugin for ScoreDisplayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_score_display).add_systems(
            Update,
            (
                update_score_display,
                update_acceleration_display,
                update_lives_display,
            ),
        );
    }
}

#[derive(Component)]
struct ScoreDisplay;

#[derive(Component)]
struct AccelerationDisplay;

#[derive(Component)]
struct LivesDisplay;

fn display_text(value: i64, y: f32) -> impl Bundle {
    (
        Text2d::new(value.to_string()),
        TextFont {
            font_size: FontSize::Px(24.0),
            ..default()
        },
        TextColor(Color::BLACK),
        Anchor::TOP_LEFT,
        Transform::from_xyz(70.0 - WIDTH / 2.0, HEIGHT / 2.0 - y, 10.0),
    )
}

fn spawn_score_display(
    mut commands: Commands,
    score: Res<Score>,
    credits: Res<AccelerationCredits>,
    lives: Res<Lives>,
) {
    commands.spawn((ScoreDisplay, display_text(score.0, 385.0)));
    commands.spawn((AccelerationDisplay, display_text(credits.0, 415.0)));
    commands.spawn((LivesDisplay, display_text(lives.0, 355.0)));
}

fn update_lives_display(lives: Res<Lives>, mut display: Single<&mut Text2d, With<LivesDisplay>>) {
    if lives.is_changed() {
        display.0 = lives.0.to_string();
    }
}

fn update_acceleration_display(
    credits: Res<AccelerationCredits>,
    mut display: Single<&mut Text2d, With<AccelerationDisplay>>,
) {
    if credits.is_changed() {
        display.0 = credits.0.to_string();
    }
}

fn update_score_display(score: Res<Score>, mut display: Single<&mut Text2d, With<ScoreDisplay>>) {
    if score.is_changed() {
        display.0 = score.0.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bonus::{Bonus, BonusPlugin},
        collision::PlayerCollisions,
    };

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<PlayerCollisions>()
            .add_plugins((BonusPlugin, ScoreDisplayPlugin));
        app
    }

    #[test]
    fn displays_score_at_map_position_and_updates_without_moving() {
        let mut app = app();
        app.update();
        let mut displays =
            app.world_mut()
                .query_filtered::<(&Text2d, &Transform, &Anchor, &TextFont, &TextColor), With<ScoreDisplay>>();
        let (text, transform, anchor, font, color) = displays.single(app.world()).unwrap();
        assert_eq!(text.0, "0");
        assert_eq!(transform.translation, Vec3::new(-250.0, -145.0, 10.0));
        assert_eq!(*anchor, Anchor::TOP_LEFT);
        assert_eq!(font.font_size, FontSize::Px(24.0));
        assert_eq!(color.0, Color::BLACK);
        let position = transform.translation;
        let score_font = font.clone();
        let mut acceleration_displays = app.world_mut().query_filtered::<(
            &Text2d,
            &Transform,
            &Anchor,
            &TextFont,
            &TextColor,
        ), With<AccelerationDisplay>>();
        let (text, transform, anchor, font, color) =
            acceleration_displays.single(app.world()).unwrap();
        assert_eq!(text.0, "0");
        assert_eq!(transform.translation, position + Vec3::new(0.0, -30.0, 0.0));
        assert_eq!(*anchor, Anchor::TOP_LEFT);
        assert_eq!(font.font_size, score_font.font_size);
        assert_eq!(color.0, Color::BLACK);
        let mut lives_displays = app.world_mut().query_filtered::<(
            &Text2d,
            &Transform,
            &Anchor,
            &TextFont,
            &TextColor,
        ), With<LivesDisplay>>();
        let (text, transform, anchor, font, color) = lives_displays.single(app.world()).unwrap();
        assert_eq!(text.0, "3");
        assert_eq!(transform.translation, position + Vec3::new(0.0, 30.0, 0.0));
        assert_eq!(*anchor, Anchor::TOP_LEFT);
        assert_eq!(font.font_size, score_font.font_size);
        assert_eq!(color.0, Color::BLACK);

        for value in [100, -1234, i64::MIN] {
            app.world_mut().resource_mut::<Score>().0 = value;
            app.world_mut().resource_mut::<AccelerationCredits>().0 = value;
            app.world_mut().resource_mut::<Lives>().0 = value;
            app.world_mut().run_schedule(Update);
            let (text, transform, anchor, _, _) = displays.single(app.world()).unwrap();
            assert_eq!(text.0, value.to_string());
            assert_eq!(transform.translation, position);
            assert_eq!(*anchor, Anchor::TOP_LEFT);
            let (text, transform, anchor, _, _) =
                acceleration_displays.single(app.world()).unwrap();
            assert_eq!(text.0, value.to_string());
            assert_eq!(transform.translation, position + Vec3::new(0.0, -30.0, 0.0));
            assert_eq!(*anchor, Anchor::TOP_LEFT);
            let (text, transform, anchor, _, _) = lives_displays.single(app.world()).unwrap();
            assert_eq!(text.0, value.to_string());
            assert_eq!(transform.translation, position + Vec3::new(0.0, 30.0, 0.0));
            assert_eq!(*anchor, Anchor::TOP_LEFT);
        }
    }

    #[test]
    fn initial_text_uses_existing_score_and_collection_updates_it() {
        let mut app = app();
        app.world_mut().resource_mut::<Score>().0 = 5;
        app.world_mut().resource_mut::<AccelerationCredits>().0 = 7;
        app.world_mut().resource_mut::<Lives>().0 = 4;
        app.update();
        let mut texts = app
            .world_mut()
            .query_filtered::<&Text2d, With<ScoreDisplay>>();
        assert_eq!(texts.single(app.world()).unwrap().0, "5");
        let mut acceleration_texts = app
            .world_mut()
            .query_filtered::<&Text2d, With<AccelerationDisplay>>();
        assert_eq!(acceleration_texts.single(app.world()).unwrap().0, "7");
        let mut lives_texts = app
            .world_mut()
            .query_filtered::<&Text2d, With<LivesDisplay>>();
        assert_eq!(lives_texts.single(app.world()).unwrap().0, "4");

        let player = app.world_mut().spawn_empty().id();
        let first = app
            .world_mut()
            .spawn(Bonus {
                score: 100,
                acceleration: 40,
                lives: 1,
            })
            .id();
        let second = app
            .world_mut()
            .spawn(Bonus {
                score: -20,
                acceleration: -10,
                lives: 2,
            })
            .id();
        app.world_mut().resource_mut::<PlayerCollisions>().0 =
            vec![(player, first), (player, second)];
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().run_schedule(Update);

        assert_eq!(app.world().resource::<Score>().0, 85);
        assert_eq!(texts.single(app.world()).unwrap().0, "85");
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 37);
        assert_eq!(acceleration_texts.single(app.world()).unwrap().0, "37");
        assert_eq!(app.world().resource::<Lives>().0, 7);
        assert_eq!(lives_texts.single(app.world()).unwrap().0, "7");
        assert!(app.world().get_entity(first).is_err());
        assert!(app.world().get_entity(second).is_err());
    }

    #[test]
    fn map_projection_keeps_the_display_aligned_in_letterboxed_viewports() {
        use bevy::camera::CameraProjection;

        let mut app = app();
        app.add_systems(Startup, crate::setup_camera)
            .add_systems(Update, crate::fit_viewport);
        let window = app
            .world_mut()
            .spawn((Window::default(), crate::PrimaryWindow))
            .id();
        for (window_size, viewport_position, viewport_size) in [
            (UVec2::new(640, 480), UVec2::ZERO, UVec2::new(640, 480)),
            (
                UVec2::new(1280, 720),
                UVec2::new(160, 0),
                UVec2::new(960, 720),
            ),
            (
                UVec2::new(640, 960),
                UVec2::new(0, 240),
                UVec2::new(640, 480),
            ),
        ] {
            app.world_mut()
                .entity_mut(window)
                .get_mut::<Window>()
                .unwrap()
                .resolution = (window_size.x, window_size.y).into();
            app.update();
            let mut camera_query = app
                .world_mut()
                .query_filtered::<(&Camera, &Projection), With<crate::GameCamera>>();
            let (camera, projection) = camera_query.single(app.world()).unwrap();
            let viewport = camera.viewport.as_ref().unwrap();
            assert_eq!(viewport.physical_position, viewport_position);
            assert_eq!(viewport.physical_size, viewport_size);
            let Projection::Orthographic(mut projection) = projection.clone() else {
                panic!("expected orthographic map camera");
            };
            projection.update(viewport_size.x as f32, viewport_size.y as f32);
            let mut displays = app
                .world_mut()
                .query_filtered::<&Transform, With<ScoreDisplay>>();
            let position = displays.single(app.world()).unwrap().translation;
            let clip = projection.get_clip_from_view().project_point3(position);
            let pixel = viewport_position.as_vec2()
                + Vec2::new(
                    (clip.x + 1.0) * viewport_size.x as f32 / 2.0,
                    (1.0 - clip.y) * viewport_size.y as f32 / 2.0,
                );
            let expected = viewport_position.as_vec2()
                + Vec2::new(70.0, 385.0) * (viewport_size.y as f32 / HEIGHT);
            assert!(
                (pixel - expected).length() < 0.001,
                "{window_size:?}: {pixel:?} != {expected:?}"
            );
            let mut lives = app
                .world_mut()
                .query_filtered::<&Transform, With<LivesDisplay>>();
            let position = lives.single(app.world()).unwrap().translation;
            let clip = projection.get_clip_from_view().project_point3(position);
            let pixel = viewport_position.as_vec2()
                + Vec2::new(
                    (clip.x + 1.0) * viewport_size.x as f32 / 2.0,
                    (1.0 - clip.y) * viewport_size.y as f32 / 2.0,
                );
            let expected = viewport_position.as_vec2()
                + Vec2::new(70.0, 355.0) * (viewport_size.y as f32 / HEIGHT);
            assert!(
                (pixel - expected).length() < 0.001,
                "{window_size:?}: {pixel:?} != {expected:?}"
            );
            let mut credits = app
                .world_mut()
                .query_filtered::<&Transform, With<AccelerationDisplay>>();
            let credit_position = credits.single(app.world()).unwrap().translation;
            let clip = projection
                .get_clip_from_view()
                .project_point3(credit_position);
            let pixel = viewport_position.as_vec2()
                + Vec2::new(
                    (clip.x + 1.0) * viewport_size.x as f32 / 2.0,
                    (1.0 - clip.y) * viewport_size.y as f32 / 2.0,
                );
            let expected = viewport_position.as_vec2()
                + Vec2::new(70.0, 415.0) * (viewport_size.y as f32 / HEIGHT);
            assert!(
                (pixel - expected).length() < 0.001,
                "{window_size:?}: {pixel:?} != {expected:?}"
            );
        }
    }
}
