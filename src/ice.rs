use bevy::prelude::*;

use crate::{
    collision::{DetectCollisions, PlayerCollisions},
    level_outcome::GameplayPhase,
    player::Player,
};

pub struct IcePlugin;

impl Plugin for IcePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            update_ice_contacts
                .in_set(GameplayPhase::RespondContacts)
                .after(DetectCollisions),
        );
    }
}

#[derive(Component)]
pub(crate) struct Ice;

fn update_ice_contacts(
    collisions: Res<PlayerCollisions>,
    ice: Query<(), With<Ice>>,
    mut players: Query<(Entity, &mut Player)>,
) {
    // Like the original game loop, contacts select the next movement tick's mode.
    for (entity, mut player) in &mut players {
        player.on_ice = collisions
            .0
            .iter()
            .any(|&(source, target)| source == entity && ice.contains(target));
    }
}
