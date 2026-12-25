use bevy::prelude::*;

use crate::{level::LevelSpawned, level_outcome::LevelStatus, overlay::OverlayMessage};

const COUNTDOWN_START: u32 = 3;
const STEP_SECONDS: f32 = 1.0;

pub struct CountdownPlugin;

impl Plugin for CountdownPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, freeze_gameplay)
            .add_systems(Update, (tick_countdown, start_countdown).chain());
    }
}

/// Counts down in game time once the level has spawned; gameplay starts as soon as the last
/// second has passed.
#[derive(Resource, Debug)]
struct Countdown {
    remaining: u32,
    timer: Timer,
}

fn freeze_gameplay(mut status: ResMut<LevelStatus>) {
    *status = LevelStatus::Countdown;
}

fn start_countdown(
    mut commands: Commands,
    mut spawned: MessageReader<LevelSpawned>,
    mut status: ResMut<LevelStatus>,
    mut overlay: ResMut<OverlayMessage>,
) {
    if spawned.read().count() == 0 {
        return;
    }
    *status = LevelStatus::Countdown;
    commands.insert_resource(Countdown {
        remaining: COUNTDOWN_START,
        timer: Timer::from_seconds(STEP_SECONDS, TimerMode::Repeating),
    });
    overlay.show(COUNTDOWN_START.to_string());
}

fn tick_countdown(
    mut commands: Commands,
    time: Res<Time>,
    countdown: Option<ResMut<Countdown>>,
    mut status: ResMut<LevelStatus>,
    mut overlay: ResMut<OverlayMessage>,
) {
    let Some(mut countdown) = countdown else {
        return;
    };
    countdown.timer.tick(time.delta());
    for _ in 0..countdown.timer.times_finished_this_tick() {
        countdown.remaining -= 1;
        if countdown.remaining == 0 {
            overlay.hide();
            *status = LevelStatus::InProgress;
            commands.remove_resource::<Countdown>();
            return;
        }
        overlay.show(countdown.remaining.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{level_outcome::LevelOutcomePlugin, player::PlayerPlugin};
    use std::time::Duration;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<OverlayMessage>()
            .add_message::<LevelSpawned>()
            .add_plugins((LevelOutcomePlugin, CountdownPlugin));
        app.update();
        app
    }

    fn advance(app: &mut App, millis: u64) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(millis));
        app.world_mut().run_schedule(Update);
    }

    fn state(app: &App) -> (LevelStatus, Option<String>) {
        (
            *app.world().resource::<LevelStatus>(),
            app.world().resource::<OverlayMessage>().0.clone(),
        )
    }

    #[test]
    fn counts_down_after_level_spawned_and_starts_gameplay_after_last_second() {
        let mut app = app();
        advance(&mut app, 5000);
        assert_eq!(state(&app), (LevelStatus::Countdown, None));

        app.world_mut().write_message(LevelSpawned);
        advance(&mut app, 0);
        assert_eq!(state(&app), (LevelStatus::Countdown, Some("3".into())));

        advance(&mut app, 900);
        assert_eq!(state(&app), (LevelStatus::Countdown, Some("3".into())));
        advance(&mut app, 100);
        assert_eq!(state(&app), (LevelStatus::Countdown, Some("2".into())));
        advance(&mut app, 1000);
        assert_eq!(state(&app), (LevelStatus::Countdown, Some("1".into())));
        advance(&mut app, 900);
        assert_eq!(state(&app), (LevelStatus::Countdown, Some("1".into())));
        advance(&mut app, 100);
        assert_eq!(state(&app), (LevelStatus::InProgress, None));
        assert!(!app.world().contains_resource::<Countdown>());

        *app.world_mut().resource_mut::<LevelStatus>() =
            LevelStatus::Failed(crate::player::PlayerFailure::Collision);
        app.world_mut().write_message(LevelSpawned);
        advance(&mut app, 0);
        assert_eq!(state(&app), (LevelStatus::Countdown, Some("3".into())));
        advance(&mut app, 3000);
        assert_eq!(state(&app), (LevelStatus::InProgress, None));
    }

    #[test]
    fn player_does_not_move_during_countdown() {
        use crate::{collision::PlayerCollisions, player::Player};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<OverlayMessage>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<PlayerCollisions>()
            .add_message::<LevelSpawned>()
            .add_plugins((PlayerPlugin, LevelOutcomePlugin, CountdownPlugin));
        app.update();
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default(), Sprite::default()))
            .id();
        let run_fixed_ticks = |app: &mut App| {
            for _ in 0..10 {
                app.world_mut()
                    .resource_mut::<Time<Fixed>>()
                    .advance_by(Duration::from_secs_f64(1.0 / 60.0));
                app.world_mut().run_schedule(FixedUpdate);
            }
            app.world().get::<Transform>(player).unwrap().translation
        };
        assert_eq!(run_fixed_ticks(&mut app), Vec3::ZERO);

        *app.world_mut().resource_mut::<LevelStatus>() = LevelStatus::InProgress;
        assert_ne!(run_fixed_ticks(&mut app), Vec3::ZERO);
    }
}
