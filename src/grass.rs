use bevy::prelude::*;

use crate::{
    collision::{DetectCollisions, PlayerCollisions},
    level_outcome::GameplayPhase,
    player::Player,
};

pub struct GrassPlugin;

impl Plugin for GrassPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            update_grass_contacts
                .in_set(GameplayPhase::RespondContacts)
                .after(DetectCollisions),
        );
    }
}

#[derive(Component)]
pub(crate) struct Grass;

fn update_grass_contacts(
    collisions: Res<PlayerCollisions>,
    grass: Query<(), With<Grass>>,
    mut players: Query<(Entity, &mut Player)>,
) {
    // Terrain contacts select the next movement tick's behavior, as with ice.
    for (entity, mut player) in &mut players {
        player.on_grass = collisions
            .0
            .iter()
            .any(|&(source, target)| source == entity && grass.contains(target));
    }
}
