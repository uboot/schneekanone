use bevy::prelude::*;

use crate::{
    level::{CurrentLevel, LAST_LEVEL, LoadLevel},
    level_outcome::LevelStatus,
    overlay::OverlayMessage,
};

const LEVEL_COMPLETE_SECONDS: f32 = 1.0;
const YOU_WIN_SECONDS: f32 = 3.0;

pub struct ProgressionPlugin;

impl Plugin for ProgressionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (handle_success, finish_transition).chain());
    }
}

/// What happens once the timer after finishing a level runs out.
#[derive(Resource, Debug)]
enum Transition {
    NextLevel(u32, Timer),
    Win(Timer),
}

fn handle_success(
    mut commands: Commands,
    status: Res<LevelStatus>,
    current: Res<CurrentLevel>,
    mut overlay: ResMut<OverlayMessage>,
) {
    if !status.is_changed() || *status != LevelStatus::Succeeded {
        return;
    }
    if current.0 < LAST_LEVEL {
        overlay.show("Level complete");
        commands.insert_resource(Transition::NextLevel(
            current.0 + 1,
            Timer::from_seconds(LEVEL_COMPLETE_SECONDS, TimerMode::Once),
        ));
    } else {
        info!("All levels completed");
        overlay.show("You Win");
        commands.insert_resource(Transition::Win(Timer::from_seconds(
            YOU_WIN_SECONDS,
            TimerMode::Once,
        )));
    }
}

fn finish_transition(
    mut commands: Commands,
    time: Res<Time>,
    transition: Option<ResMut<Transition>>,
    mut load: MessageWriter<LoadLevel>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut transition) = transition else {
        return;
    };
    match &mut *transition {
        Transition::NextLevel(level, timer) => {
            if timer.tick(time.delta()).just_finished() {
                load.write(LoadLevel(*level));
                commands.remove_resource::<Transition>();
            }
        }
        Transition::Win(timer) => {
            if timer.tick(time.delta()).just_finished() {
                exit.write(AppExit::Success);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn app(level: u32) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<LevelStatus>()
            .init_resource::<OverlayMessage>()
            .insert_resource(CurrentLevel(level))
            .add_message::<LoadLevel>()
            .add_plugins(ProgressionPlugin);
        app.update();
        app
    }

    fn advance(app: &mut App, millis: u64) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(millis));
        app.world_mut().run_schedule(Update);
    }

    fn succeed(app: &mut App) {
        *app.world_mut().resource_mut::<LevelStatus>() = LevelStatus::Succeeded;
        advance(app, 0);
    }

    fn overlay(app: &App) -> Option<&str> {
        app.world().resource::<OverlayMessage>().0.as_deref()
    }

    /// Only `Update` runs here, so message buffers are never swapped and this is the total.
    fn loads(app: &App) -> Vec<LoadLevel> {
        app.world()
            .resource::<Messages<LoadLevel>>()
            .iter_current_update_messages()
            .copied()
            .collect()
    }

    #[test]
    fn finishing_a_level_shows_level_complete_then_loads_the_next_one() {
        let mut app = app(3);
        succeed(&mut app);
        assert_eq!(overlay(&app), Some("Level complete"));
        advance(&mut app, 900);
        assert!(loads(&app).is_empty());
        advance(&mut app, 100);
        assert_eq!(loads(&app), [LoadLevel(4)]);
        advance(&mut app, 5000);
        assert_eq!(loads(&app), [LoadLevel(4)]);
        assert!(app.should_exit().is_none());
    }

    #[test]
    fn finishing_the_last_level_shows_you_win_then_exits() {
        let mut app = app(LAST_LEVEL);
        succeed(&mut app);
        assert_eq!(overlay(&app), Some("You Win"));
        advance(&mut app, 2900);
        assert!(app.should_exit().is_none());
        advance(&mut app, 100);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
        assert!(loads(&app).is_empty());
    }

    #[test]
    fn failure_does_not_advance() {
        let mut app = app(3);
        *app.world_mut().resource_mut::<LevelStatus>() =
            LevelStatus::Failed(crate::player::PlayerFailure::Collision);
        advance(&mut app, 5000);
        assert!(loads(&app).is_empty());
        assert_eq!(overlay(&app), None);
    }
}
