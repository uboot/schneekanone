use std::collections::HashSet;

use bevy::prelude::*;

use crate::{
    collision::{DetectCollisions, PlayerCollisions},
    level::ObjectId,
    level_outcome::GameplayPhase,
};

pub struct BonusPlugin;

impl Plugin for BonusPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Score>()
            .init_resource::<AccelerationCredits>()
            .init_resource::<Lives>()
            .init_resource::<CollectedBonuses>()
            .add_systems(
                FixedUpdate,
                collect_bonuses
                    .in_set(CollectBonuses)
                    .in_set(GameplayPhase::RespondContacts)
                    .after(DetectCollisions),
            );
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CollectBonuses;

/// Accumulated score for the current game session.
#[derive(Resource, Default)]
pub(crate) struct Score(pub(crate) i64);

/// Accumulated acceleration credits for the current game session.
#[derive(Resource, Default)]
pub(crate) struct AccelerationCredits(pub(crate) i64);

/// Player lives for the current game session.
#[derive(Resource)]
pub(crate) struct Lives(pub(crate) i64);

impl Default for Lives {
    fn default() -> Self {
        Self(3)
    }
}

/// Level object IDs of collected bonuses, which are not respawned when the level restarts.
#[derive(Resource, Default, Debug)]
pub(crate) struct CollectedBonuses(pub(crate) HashSet<u32>);

#[derive(Component)]
pub(crate) struct Bonus {
    pub(crate) score: i64,
    pub(crate) acceleration: i64,
    pub(crate) lives: i64,
}

fn collect_bonuses(
    mut commands: Commands,
    collisions: Res<PlayerCollisions>,
    bonuses: Query<(&Bonus, Option<&ObjectId>)>,
    mut collected: ResMut<CollectedBonuses>,
    mut score: ResMut<Score>,
    mut credits: ResMut<AccelerationCredits>,
    mut lives: ResMut<Lives>,
) {
    let mut processed = HashSet::new();
    for &(_, target) in &collisions.0 {
        let Ok((bonus, id)) = bonuses.get(target) else {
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
        let life_award = bonus.lives.max(0);
        let Some(lives_total) = lives.0.checked_add(life_award) else {
            error!(
                "Could not collect bonus {target}: adding {life_award} to lives {} overflows",
                lives.0
            );
            continue;
        };
        score.0 = total;
        credits.0 = credit_total;
        lives.0 = lives_total;
        if let Some(id) = id {
            collected.0.insert(id.0);
        }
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
    fn collecting_records_the_level_object_id() {
        let mut app = app();
        app.update();
        let player = app.world_mut().spawn_empty().id();
        let bonus = app
            .world_mut()
            .spawn((
                Bonus {
                    score: 1,
                    acceleration: 0,
                    lives: 0,
                },
                ObjectId(12),
            ))
            .id();
        app.world_mut().resource_mut::<PlayerCollisions>().0 = vec![(player, bonus)];
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            app.world().resource::<CollectedBonuses>().0,
            HashSet::from([12])
        );
    }

    #[test]
    fn collects_each_bonus_once_and_ignores_other_contacts() {
        let mut app = app();
        assert_eq!(app.world().resource::<Score>().0, 0);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 0);
        assert_eq!(app.world().resource::<Lives>().0, 3);
        let player = app.world_mut().spawn_empty().id();
        let first = app
            .world_mut()
            .spawn(Bonus {
                score: 100,
                acceleration: 10,
                lives: 2,
            })
            .id();
        let second = app
            .world_mut()
            .spawn(Bonus {
                score: -25,
                acceleration: -3,
                lives: i64::MIN,
            })
            .id();
        let zero = app
            .world_mut()
            .spawn(Bonus {
                score: 0,
                acceleration: 0,
                lives: 0,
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
        assert_eq!(app.world().resource::<Lives>().0, 5);
        for id in [first, second, zero] {
            assert!(app.world().get_entity(id).is_err());
        }
        assert!(app.world().get_entity(other).is_ok());
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Score>().0, 75);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 7);
        assert_eq!(app.world().resource::<Lives>().0, 5);
    }

    #[test]
    fn any_overflow_leaves_all_values_and_bonus_unchanged() {
        for (initial_score, initial_credits, initial_lives, award_score, award_credits) in [
            (i64::MAX, 8, 2, 1, 4),
            (i64::MIN, 8, 2, -1, 4),
            (8, i64::MAX, 2, 4, 1),
            (8, i64::MIN, 2, 4, -1),
            (8, 8, i64::MAX, 4, 4),
        ] {
            let mut app = app();
            app.world_mut().resource_mut::<Score>().0 = initial_score;
            app.world_mut().resource_mut::<AccelerationCredits>().0 = initial_credits;
            app.world_mut().resource_mut::<Lives>().0 = initial_lives;
            let player = app.world_mut().spawn_empty().id();
            let target = app
                .world_mut()
                .spawn(Bonus {
                    score: award_score,
                    acceleration: award_credits,
                    lives: 1,
                })
                .id();
            let valid = app
                .world_mut()
                .spawn(Bonus {
                    score: 0,
                    acceleration: 0,
                    lives: 0,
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
            assert_eq!(app.world().resource::<Lives>().0, initial_lives);
            assert!(app.world().get_entity(target).is_ok());
            assert!(app.world().get_entity(valid).is_err());
        }
    }
}
