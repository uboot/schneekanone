# Schneekanone

Schneekanone is a small 2D skiing game written in Rust with
[Bevy](https://bevy.org/). Steer the skier down the slope, avoid obstacles, and
collect bonuses on the way to the finish.

## Play

You need a Rust toolchain with Cargo installed. From the repository root, run:

```sh
cargo run
```

The game opens in a 640 × 480 window and plays `assets/level_1.json` through
`assets/level_19.json` in order. Once the
level is loaded, a countdown from 3 to 1 is shown and the skier starts moving
as soon as the last second has passed.

| Key         | Action      |
|-------------|-------------|
| Left arrow  | Steer left  |
| Right arrow | Steer right |

The skier moves downhill automatically. Stay on the slope, avoid obstacles, and
reach the finish. Grass slows the skier and ice changes how steering affects
travel. The HUD displays score, acceleration credits, and lives; bonuses can
change these values. Each death costs a life. While lives remain, the level
restarts shortly afterwards with a new countdown; losing the last life shows
"Game Over" for 3 seconds and then exits the game.

Run the automated tests with:

```sh
cargo test
```

## How the code is organized

The executable starts in `src/main.rs`. It configures Bevy's window, camera,
image sampling, and game plugins. Gameplay features are separated into modules:

| File                         | Responsibility                                                                |
|------------------------------|-------------------------------------------------------------------------------|
| `src/player.rs`              | Player state, steering, and movement                                          |
| `src/level.rs`               | Loads and validates level JSON, spawns level objects, and moves level sprites |
| `src/collision.rs`           | Pixel-mask collision detection                                                |
| `src/bonus.rs`               | Bonus collection, score, acceleration credits, and lives                      |
| `src/ice.rs`, `src/grass.rs` | Terrain contact effects                                                       |
| `src/animation.rs`           | Animated tile updates                                                         |
| `src/level_outcome.rs`       | Gameplay phase ordering and success/failure state                             |
| `src/score_display.rs`       | HUD text                                                                      |
| `src/overlay.rs`             | Large centered overlay message (countdown, later e.g. "Game Over")            |
| `src/progression.rs`         | Advancing to the next level and winning after the last one                    |
| `src/death.rs`               | Life loss on death, level restart, and "Game Over" exit                       |
| `src/countdown.rs`           | Start-of-level countdown (3, 2, 1) that holds gameplay until it ends          |

The `assets/` directory contains the level JSON and images the Bevy app loads,
including collision-mask images. The level loader starts with
`level_1.json`.

## Bevy ECS in this game

Bevy uses an Entity-Component-System (ECS) architecture. Instead of making each
game object a large object-oriented type, the game represents an object as an
**entity** (an ID) with a combination of **components**. **Systems** query
entities with the data they need and update that data. This makes behavior
composable: systems can target entities by their component combinations rather
than by a deep class hierarchy.

For example, the player entity is assembled from a `Player` component plus
rendering components such as `Sprite` and `Transform`; level spawning adds a
`Collider` where appropriate. A bonus is identified by its `Bonus` component,
while terrain and finish entities carry marker components such as `Ice`,
`Grass`, and `Finish`. These components describe data or roles; they do not
contain the whole game loop.

Systems express behavior through their parameters:

- `move_player` queries mutable player, transform, and sprite data, and reads
  keyboard input and fixed time.
- `detect_collisions` queries player and target entities with colliders and
  writes the current overlaps to the `PlayerCollisions` resource.
- Contact systems use those overlaps to update terrain effects, collect bonuses,
  or conclude the level.

In Bevy, `Res<T>` accesses a shared **resource**, and `ResMut<T>` accesses one
mutably. Resources hold state that is global to the game rather than attached to
one entity; here they include `Score`, `Lives`, `AccelerationCredits`,
`PlayerCollisions`, and `LevelStatus`. Queries can also filter by component, for
example to find entities `With<Finish>` or to exclude the player with
`Without<Player>`.

Each gameplay module provides a Bevy **plugin** that registers its systems and
any initialization it needs. `main.rs` composes those plugins into the app. This
keeps feature setup modular while allowing systems in different modules to work
on the same entities and resources.

Gameplay updates use Bevy's `FixedUpdate` schedule at 60 ticks per second. The
`LevelOutcomePlugin` groups and orders the work so each tick proceeds through
movement, failure checks, contact detection, fatal-contact handling, contact
responses, and finish checks. In particular, collision detection runs after
movement, so it checks the new positions for that tick. Once `LevelStatus`
becomes successful or failed, the gameplay phases stop running; rendering and
the HUD can continue updating.
