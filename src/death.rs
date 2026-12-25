use bevy::prelude::*;

use crate::{
    bonus::Lives, level::RestartLevel, level_outcome::LevelStatus, overlay::OverlayMessage,
};

const GAME_OVER_SECONDS: f32 = 3.0;
const RESTART_DELAY_SECONDS: f32 = 1.0;

pub struct DeathPlugin;

impl Plugin for DeathPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (handle_death, finish_death).chain());
    }
}

/// What happens once the timer after a death finishes.
#[derive(Resource, Debug)]
enum Aftermath {
    Restart(Timer),
    GameOver(Timer),
}

/// Each death costs a life; the level restarts while lives remain, otherwise the game ends.
fn handle_death(
    mut commands: Commands,
    status: Res<LevelStatus>,
    mut lives: ResMut<Lives>,
    mut overlay: ResMut<OverlayMessage>,
) {
    if !status.is_changed() || !matches!(*status, LevelStatus::Failed(_)) {
        return;
    }
    lives.0 -= 1;
    if lives.0 <= 0 {
        info!("Game over: no lives left");
        overlay.show("Game Over");
        commands.insert_resource(Aftermath::GameOver(Timer::from_seconds(
            GAME_OVER_SECONDS,
            TimerMode::Once,
        )));
    } else {
        info!("Restarting level, {} lives left", lives.0);
        commands.insert_resource(Aftermath::Restart(Timer::from_seconds(
            RESTART_DELAY_SECONDS,
            TimerMode::Once,
        )));
    }
}

fn finish_death(
    mut commands: Commands,
    time: Res<Time>,
    aftermath: Option<ResMut<Aftermath>>,
    mut restart: MessageWriter<RestartLevel>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut aftermath) = aftermath else {
        return;
    };
    match &mut *aftermath {
        Aftermath::Restart(timer) => {
            if timer.tick(time.delta()).just_finished() {
                restart.write(RestartLevel);
                commands.remove_resource::<Aftermath>();
            }
        }
        Aftermath::GameOver(timer) => {
            if timer.tick(time.delta()).just_finished() {
                exit.write(AppExit::Success);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::PlayerFailure;
    use std::time::Duration;

    fn app(lives: i64) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<LevelStatus>()
            .init_resource::<OverlayMessage>()
            .insert_resource(Lives(lives))
            .add_message::<RestartLevel>()
            .add_plugins(DeathPlugin);
        app.update();
        app
    }

    fn advance(app: &mut App, millis: u64) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(millis));
        app.world_mut().run_schedule(Update);
    }

    fn die(app: &mut App) {
        *app.world_mut().resource_mut::<LevelStatus>() =
            LevelStatus::Failed(PlayerFailure::Collision);
        advance(app, 0);
    }

    fn overlay(app: &App) -> Option<&str> {
        app.world().resource::<OverlayMessage>().0.as_deref()
    }

    #[test]
    fn losing_the_last_life_shows_game_over_for_three_seconds_then_exits() {
        let mut app = app(1);
        die(&mut app);
        assert_eq!(app.world().resource::<Lives>().0, 0);
        assert_eq!(overlay(&app), Some("Game Over"));
        assert!(app.should_exit().is_none());

        advance(&mut app, 2900);
        assert!(app.should_exit().is_none());
        advance(&mut app, 100);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
        assert_eq!(restarts(&app), 0);
    }

    /// Only `Update` runs here, so message buffers are never swapped and this is the total.
    fn restarts(app: &App) -> usize {
        app.world().resource::<Messages<RestartLevel>>().len()
    }

    #[test]
    fn death_with_lives_left_costs_one_life_and_restarts_after_a_second() {
        let mut app = app(3);
        die(&mut app);
        assert_eq!(app.world().resource::<Lives>().0, 2);
        advance(&mut app, 900);
        assert_eq!(restarts(&app), 0);
        advance(&mut app, 100);
        assert_eq!(restarts(&app), 1);
        advance(&mut app, 5000);
        assert_eq!(restarts(&app), 1);
        assert_eq!(app.world().resource::<Lives>().0, 2);
        assert_eq!(overlay(&app), None);
        assert!(app.should_exit().is_none());

        *app.world_mut().resource_mut::<LevelStatus>() = LevelStatus::Countdown;
        advance(&mut app, 0);
        die(&mut app);
        assert_eq!(app.world().resource::<Lives>().0, 1);
        advance(&mut app, 1000);
        assert_eq!(restarts(&app), 2);
    }

    #[test]
    fn success_does_not_cost_a_life() {
        let mut app = app(1);
        *app.world_mut().resource_mut::<LevelStatus>() = LevelStatus::Succeeded;
        advance(&mut app, 5000);
        assert_eq!(app.world().resource::<Lives>().0, 1);
        assert_eq!(overlay(&app), None);
        assert!(app.should_exit().is_none());
    }
}
