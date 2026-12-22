use std::collections::HashSet;

use bevy::prelude::*;

use crate::collision::{DetectCollisions, PlayerCollisions};

pub struct BonusPlugin;

impl Plugin for BonusPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Score>()
            .init_resource::<AccelerationCredits>()
            .add_systems(FixedUpdate, collect_bonuses.after(DetectCollisions));
    }
}

/// Accumulated score for the current game session.
#[derive(Resource, Default)]
pub(crate) struct Score(pub(crate) i64);

/// Accumulated acceleration credits for the current game session.
#[derive(Resource, Default)]
pub(crate) struct AccelerationCredits(pub(crate) i64);

#[derive(Component)]
pub(crate) struct Bonus {
    pub(crate) score: i64,
    pub(crate) acceleration: i64,
}

fn collect_bonuses(
    mut commands: Commands,
    collisions: Res<PlayerCollisions>,
    bonuses: Query<&Bonus>,
    mut score: ResMut<Score>,
    mut credits: ResMut<AccelerationCredits>,
) {
    let mut processed = HashSet::new();
    for &(_, target) in &collisions.0 {
        let Ok(bonus) = bonuses.get(target) else {
            continue;
        };
        if !processed.insert(target) {
            continue;
        }
        let Some(total) = score.0.checked_add(bonus.score) else {
            error!(
                "Could not collect bonus {target}: adding {} to score {} overflows",
                bonus.score, score.0
            );
            continue;
        };
        let Some(credit_total) = credits.0.checked_add(bonus.acceleration) else {
            error!(
                "Could not collect bonus {target}: adding {} to acceleration credits {} overflows",
                bonus.acceleration, credits.0
            );
            continue;
        };
        score.0 = total;
        credits.0 = credit_total;
        commands.entity(target).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<PlayerCollisions>()
            .add_plugins(BonusPlugin);
        app
    }

    #[test]
    fn collects_each_bonus_once_and_ignores_other_contacts() {
        let mut app = app();
        assert_eq!(app.world().resource::<Score>().0, 0);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 0);
        let player = app.world_mut().spawn_empty().id();
        let first = app
            .world_mut()
            .spawn(Bonus {
                score: 100,
                acceleration: 10,
            })
            .id();
        let second = app
            .world_mut()
            .spawn(Bonus {
                score: -25,
                acceleration: -3,
            })
            .id();
        let zero = app
            .world_mut()
            .spawn(Bonus {
                score: 0,
                acceleration: 0,
            })
            .id();
        let other = app.world_mut().spawn_empty().id();
        app.world_mut().resource_mut::<PlayerCollisions>().0 = vec![
            (player, first),
            (player, first),
            (player, second),
            (player, zero),
            (player, other),
        ];

        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Score>().0, 75);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 7);
        for id in [first, second, zero] {
            assert!(app.world().get_entity(id).is_err());
        }
        assert!(app.world().get_entity(other).is_ok());
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Score>().0, 75);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 7);
    }

    #[test]
    fn either_overflow_leaves_both_values_and_bonus_unchanged() {
        for (initial_score, initial_credits, award_score, award_credits) in [
            (i64::MAX, 8, 1, 4),
            (i64::MIN, 8, -1, 4),
            (8, i64::MAX, 4, 1),
            (8, i64::MIN, 4, -1),
        ] {
            let mut app = app();
            app.world_mut().resource_mut::<Score>().0 = initial_score;
            app.world_mut().resource_mut::<AccelerationCredits>().0 = initial_credits;
            let player = app.world_mut().spawn_empty().id();
            let target = app
                .world_mut()
                .spawn(Bonus {
                    score: award_score,
                    acceleration: award_credits,
                })
                .id();
            let valid = app
                .world_mut()
                .spawn(Bonus {
                    score: 0,
                    acceleration: 0,
                })
                .id();
            app.world_mut().resource_mut::<PlayerCollisions>().0 =
                vec![(player, target), (player, target), (player, valid)];
            app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(app.world().resource::<Score>().0, initial_score);
            assert_eq!(
                app.world().resource::<AccelerationCredits>().0,
                initial_credits
            );
            assert!(app.world().get_entity(target).is_ok());
            assert!(app.world().get_entity(valid).is_err());
        }
    }
}
