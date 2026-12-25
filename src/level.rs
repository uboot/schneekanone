use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use bevy::{
    asset::{
        AssetLoader, LoadContext, LoadState, RecursiveDependencyLoadState, RenderAssetUsages,
        io::Reader,
    },
    image::ImageLoaderSettings,
    prelude::*,
};
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

use crate::{
    animation::{AnimationClip, AnimationFrame, TileAnimation},
    bonus::{Bonus, CollectedBonuses},
    collision::{Collider, MaskAtlas},
    grass::Grass,
    ice::Ice,
    level_outcome::Finish,
    player::Player,
    sprite_depth, tiled_center,
};

pub struct LevelPlugin;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct LevelSpriteMovement;

/// Sent once the level's objects have been spawned successfully.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LevelSpawned;

/// Despawns the current level's objects and spawns them again from the loaded level.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RestartLevel;

/// Despawns the current level's objects and loads and spawns the given level instead.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LoadLevel(pub(crate) u32);

pub(crate) const LAST_LEVEL: u32 = 19;

/// Number of the level being played, starting at 1.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CurrentLevel(pub(crate) u32);

impl Default for CurrentLevel {
    fn default() -> Self {
        Self(1)
    }
}

pub(crate) fn level_path(level: u32) -> String {
    format!("level_{level}.json")
}

/// Marks entities spawned from the level file, which a restart replaces.
#[derive(Component)]
pub(crate) struct LevelObject;

/// The object's `id` in the level file; stable across restarts, unlike the entity.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ObjectId(pub(crate) u32);

impl Plugin for LevelPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<Level>()
            .init_asset_loader::<LevelLoader>()
            .add_message::<LevelSpawned>()
            .add_message::<RestartLevel>()
            .add_message::<LoadLevel>()
            .init_resource::<CurrentLevel>()
            .add_systems(Startup, load_level)
            .add_systems(Update, (change_level, restart_level, spawn_level).chain())
            .add_systems(FixedUpdate, move_level_sprites.in_set(LevelSpriteMovement));
    }
}

#[derive(Component)]
pub(crate) struct SpriteVelocity {
    pub(crate) world: Vec2,
    pub(crate) depth_follows_position: bool,
}

pub(crate) fn move_level_sprites(
    time: Res<Time<Fixed>>,
    mut sprites: Query<(&SpriteVelocity, &mut Transform)>,
) {
    for (velocity, mut transform) in &mut sprites {
        let displacement = velocity.world * time.delta_secs();
        transform.translation.x += displacement.x;
        transform.translation.y += displacement.y;
        if velocity.depth_follows_position {
            transform.translation.z = sprite_depth(transform.translation.truncate());
        }
    }
}

#[derive(Asset, TypePath)]
struct Level {
    map: Map,
    #[dependency]
    images: Vec<Handle<Image>>,
    #[dependency]
    masks: Vec<Option<Handle<Image>>>,
}

#[derive(Default, TypePath)]
struct LevelLoader;

#[derive(Debug, Error)]
enum LevelLoadError {
    #[error("could not read level: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not parse level JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid or unsupported level: {0}")]
    Invalid(String),
}

impl AssetLoader for LevelLoader {
    type Asset = Level;
    type Settings = ();
    type Error = LevelLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        context: &mut LoadContext<'_>,
    ) -> Result<Level, LevelLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let map: Map = serde_json::from_slice(&bytes)?;
        map.validate().map_err(LevelLoadError::Invalid)?;
        let directory = context
            .path()
            .path()
            .parent()
            .unwrap_or(Path::new(""))
            .to_path_buf();
        let image_paths: Vec<_> = map
            .tilesets
            .iter()
            .map(|tileset| directory.join(&tileset.image))
            .collect();
        let images = image_paths
            .into_iter()
            .map(|path| context.load(path))
            .collect();
        let mask_paths = map
            .tilesets
            .iter()
            .map(Tileset::mask_path)
            .collect::<Result<Vec<_>, _>>()
            .map_err(LevelLoadError::Invalid)?;
        let masks = mask_paths
            .into_iter()
            .map(|path| {
                path.map(|path| {
                    context
                        .load_builder()
                        .with_settings(|settings: &mut ImageLoaderSettings| {
                            settings.asset_usage = RenderAssetUsages::MAIN_WORLD;
                        })
                        .load(directory.join(path))
                })
            })
            .collect();
        Ok(Level { map, images, masks })
    }

    fn extensions(&self) -> &[&str] {
        &["json"]
    }
}

#[derive(Debug, Deserialize)]
struct Map {
    orientation: String,
    layers: Vec<Layer>,
    tilesets: Vec<Tileset>,
}

#[derive(Debug, Deserialize)]
struct Layer {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default = "visible")]
    visible: bool,
    #[serde(default = "opaque")]
    opacity: f32,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    offsetx: f32,
    #[serde(default)]
    offsety: f32,
    objects: Vec<Object>,
}

fn visible() -> bool {
    true
}

fn opaque() -> f32 {
    1.0
}

#[derive(Debug, Deserialize)]
struct Object {
    id: u32,
    #[serde(default)]
    name: String,
    gid: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    #[serde(default)]
    rotation: f32,
    #[serde(default = "visible")]
    visible: bool,
    #[serde(default)]
    properties: Vec<Property>,
}

impl Object {
    fn velocity(&self) -> Result<Option<Vec2>, String> {
        let x = self.properties.iter().find(|p| p.name == "vx");
        let y = self.properties.iter().find(|p| p.name == "vy");
        let (x, y) = match (x, y) {
            (None, None) => return Ok(None),
            (Some(x), Some(y)) => (x, y),
            _ => {
                return Err(format!(
                    "object {}: velocity requires both vx and vy",
                    self.id
                ));
            }
        };
        let component = |property: &Property| {
            let value = property.value.as_f64().map(|value| value as f32);
            match value {
                Some(value) if property.kind == "float" && value.is_finite() => Ok(value),
                _ => Err(format!(
                    "object {}: '{}' must be a finite float",
                    self.id, property.name
                )),
            }
        };
        Ok(Some(Vec2::new(component(x)?, -component(y)?)))
    }

    fn bonus_score(&self) -> Result<i64, String> {
        Ok(self.bonus_integer("score")?.unwrap_or(0))
    }

    fn bonus_xlrt(&self) -> Result<i64, String> {
        Ok(self.bonus_integer("xlrt")?.unwrap_or(0))
    }

    fn bonus_life(&self) -> Result<i64, String> {
        Ok(self.bonus_integer("life")?.unwrap_or(0))
    }

    fn bonus_integer(&self, name: &str) -> Result<Option<i64>, String> {
        let Some(property) = self
            .properties
            .iter()
            .find(|property| property.name == name)
        else {
            return Ok(None);
        };
        if property.kind != "int" {
            return Err(format!(
                "object {}: bonus {name} must have type 'int'",
                self.id
            ));
        }
        property.value.as_i64().map(Some).ok_or_else(|| {
            format!(
                "object {}: bonus {name} must be a signed 64-bit integer",
                self.id
            )
        })
    }
}

#[derive(Debug, Deserialize)]
struct Property {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    value: Value,
}

impl Property {
    fn validate(&self) -> Result<(), String> {
        let valid = match self.kind.as_str() {
            "int" => self.value.as_i64().is_some(),
            "float" => self.value.is_number(),
            "bool" => self.value.is_boolean(),
            "string" | "color" | "file" => self.value.is_string(),
            "object" => self.value.as_u64().is_some(),
            _ => return Err(format!("unsupported property type '{}'", self.kind)),
        };
        if valid {
            Ok(())
        } else {
            Err(format!(
                "property '{}' does not match type '{}'",
                self.name, self.kind
            ))
        }
    }
}

#[derive(Debug, Deserialize)]
struct Tileset {
    firstgid: u32,
    tilecount: u32,
    columns: u32,
    tilewidth: u32,
    tileheight: u32,
    image: String,
    #[serde(default)]
    spacing: u32,
    #[serde(default)]
    margin: u32,
    #[serde(default)]
    tiles: Vec<Tile>,
}

#[derive(Debug, Deserialize)]
struct Tile {
    id: u32,
    animation: Option<Vec<AnimationFrame>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjectKind {
    Bonus,
    Finish,
    Grass,
    Ice,
    Player,
}

impl ObjectKind {
    fn from_gid(gid: u32) -> Option<Self> {
        // These GIDs are fixed across all exported level files.
        match gid {
            2..=5 => Some(Self::Bonus),
            21 => Some(Self::Finish),
            22 => Some(Self::Grass),
            23 => Some(Self::Ice),
            42..=51 => Some(Self::Player),
            _ => None,
        }
    }
}

impl Tileset {
    fn validate_animations(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for tile in &self.tiles {
            if tile.id >= self.tilecount || !ids.insert(tile.id) {
                return Err(format!("invalid or duplicate tile ID {}", tile.id));
            }
            if let Some(frames) = &tile.animation {
                let player_frame = self
                    .firstgid
                    .checked_add(tile.id)
                    .and_then(ObjectKind::from_gid)
                    == Some(ObjectKind::Player);
                if self.is_single_image() || player_frame {
                    return Err(format!("tile {} uses an unsupported animation", tile.id));
                }
                AnimationClip::new(frames).map_err(|error| format!("tile {}: {error}", tile.id))?;
                for frame in frames {
                    if frame.tileid >= self.tilecount {
                        return Err(format!(
                            "tile {}: animation frame {} is outside the tileset",
                            tile.id, frame.tileid
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn is_single_image(&self) -> bool {
        self.columns == 0 || self.image == "background.png"
    }

    fn mask_path(&self) -> Result<Option<PathBuf>, String> {
        if self.is_single_image() {
            return Ok(None);
        }
        let image = Path::new(&self.image);
        let stem = image
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| format!("invalid atlas image path '{}'", self.image))?;
        let extension = image
            .extension()
            .and_then(|extension| extension.to_str())
            .ok_or_else(|| format!("atlas image '{}' has no extension", self.image))?;
        Ok(Some(
            image.with_file_name(format!("{stem}_mask.{extension}")),
        ))
    }

    fn atlas_layout(&self) -> Option<TextureAtlasLayout> {
        (!self.is_single_image()).then(|| {
            TextureAtlasLayout::from_grid(
                UVec2::new(self.tilewidth, self.tileheight),
                self.columns,
                self.tilecount.div_ceil(self.columns),
                Some(UVec2::splat(self.spacing)),
                Some(UVec2::splat(self.margin)),
            )
        })
    }
}

impl Map {
    fn tileset_for(&self, gid: u32) -> Option<(usize, usize)> {
        let (index, tileset) = self
            .tilesets
            .iter()
            .enumerate()
            .filter(|(_, tileset)| tileset.firstgid <= gid)
            .max_by_key(|(_, tileset)| tileset.firstgid)?;
        let tile = gid - tileset.firstgid;
        (tile < tileset.tilecount).then_some((index, tile as usize))
    }

    fn validate(&self) -> Result<(), String> {
        if self.orientation != "orthogonal" {
            return Err(format!("map orientation '{}'", self.orientation));
        }
        for tileset in &self.tilesets {
            if tileset.firstgid == 0
                || tileset.tilecount == 0
                || tileset.tilewidth == 0
                || tileset.tileheight == 0
                || tileset.image.is_empty()
                || (tileset.is_single_image() && tileset.tilecount != 1)
            {
                return Err(format!(
                    "invalid tileset starting at GID {}",
                    tileset.firstgid
                ));
            }
            tileset.validate_animations().map_err(|error| {
                format!("tileset starting at GID {}: {error}", tileset.firstgid)
            })?;
        }
        let mut player_count = 0;
        for layer in &self.layers {
            if layer.kind != "objectgroup" {
                return Err(format!("layer '{}' has type '{}'", layer.name, layer.kind));
            }
            if layer.opacity != 1.0 {
                return Err(format!("layer '{}' has unsupported opacity", layer.name));
            }
            for object in &layer.objects {
                let mut names = HashSet::new();
                for property in &object.properties {
                    if property.name.is_empty() || !names.insert(&property.name) {
                        return Err(format!(
                            "object {}: empty or duplicate property name",
                            object.id
                        ));
                    }
                    property
                        .validate()
                        .map_err(|error| format!("object {}: {error}", object.id))?;
                }
                object.velocity()?;
                if object.gid & 0xf000_0000 != 0 {
                    return Err(format!("object {} uses unsupported tile flips", object.id));
                }
                if object.rotation != 0.0 || object.width <= 0.0 || object.height <= 0.0 {
                    return Err(format!("object {} has unsupported geometry", object.id));
                }
                let Some((_, frame)) = self.tileset_for(object.gid) else {
                    return Err(format!(
                        "object {} has unknown GID {}",
                        object.id, object.gid
                    ));
                };
                let kind = ObjectKind::from_gid(object.gid);
                if kind == Some(ObjectKind::Bonus) {
                    object.bonus_score()?;
                    object.bonus_xlrt()?;
                    object.bonus_life()?;
                }
                if kind == Some(ObjectKind::Player) {
                    if Player::from_frame(frame).is_none() {
                        return Err(format!(
                            "object {} has unsupported player frame {frame}",
                            object.id
                        ));
                    }
                    player_count += 1;
                }
            }
        }
        if player_count != 1 {
            return Err(format!(
                "expected exactly one player object, found {player_count}"
            ));
        }
        Ok(())
    }
}

#[derive(Resource)]
struct LoadingLevel {
    path: String,
    handle: Handle<Level>,
    finished: bool,
}

impl LoadingLevel {
    fn new(assets: &AssetServer, level: u32) -> Self {
        let path = level_path(level);
        Self {
            handle: assets.load(path.clone()),
            path,
            finished: false,
        }
    }
}

fn load_level(mut commands: Commands, assets: Res<AssetServer>, current: Res<CurrentLevel>) {
    commands.insert_resource(LoadingLevel::new(&assets, current.0));
}

fn change_level(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut requests: MessageReader<LoadLevel>,
    objects: Query<Entity, With<LevelObject>>,
    mut current: ResMut<CurrentLevel>,
    mut loading: ResMut<LoadingLevel>,
    collected: Option<ResMut<CollectedBonuses>>,
) {
    let Some(&LoadLevel(level)) = requests.read().last() else {
        return;
    };
    for entity in &objects {
        commands.entity(entity).despawn();
    }
    current.0 = level;
    *loading = LoadingLevel::new(&assets, level);
    if let Some(mut collected) = collected {
        collected.0.clear();
    }
}

fn restart_level(
    mut commands: Commands,
    mut restarts: MessageReader<RestartLevel>,
    objects: Query<Entity, With<LevelObject>>,
    mut loading: ResMut<LoadingLevel>,
) {
    if restarts.read().count() == 0 {
        return;
    }
    for entity in &objects {
        commands.entity(entity).despawn();
    }
    loading.finished = false;
}

#[allow(clippy::too_many_arguments)]
fn spawn_level(
    mut commands: Commands,
    assets: Res<AssetServer>,
    levels: Res<Assets<Level>>,
    images: Res<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut loading: ResMut<LoadingLevel>,
    mut spawned: MessageWriter<LevelSpawned>,
    collected: Option<Res<CollectedBonuses>>,
) {
    if loading.finished {
        return;
    }
    if let Some(LoadState::Failed(error)) = assets.get_load_state(&loading.handle) {
        error!("Could not load {}: {error}", loading.path);
        loading.finished = true;
        return;
    }
    if let Some(RecursiveDependencyLoadState::Failed(error)) =
        assets.get_recursive_dependency_load_state(&loading.handle)
    {
        error!(
            "Could not load an image or collision mask for {}: {error}",
            loading.path
        );
        loading.finished = true;
        return;
    }
    if !assets.is_loaded_with_dependencies(&loading.handle) {
        return;
    }
    let Some(level) = levels.get(&loading.handle) else {
        return;
    };

    let collected = collected
        .map(|collected| collected.0.clone())
        .unwrap_or_default();
    if let Err(error) =
        spawn_objects_except(&mut commands, level, &mut layouts, &images, &collected)
    {
        error!("Could not spawn {}: {error}", loading.path);
        loading.finished = true;
        return;
    }
    info!("Loaded {} and spawned the player", loading.path);
    loading.finished = true;
    spawned.write(LevelSpawned);
}

#[cfg(test)]
fn spawn_objects(
    commands: &mut Commands,
    level: &Level,
    layouts: &mut Assets<TextureAtlasLayout>,
    images: &Assets<Image>,
) -> Result<(), String> {
    spawn_objects_except(commands, level, layouts, images, &HashSet::new())
}

/// Spawns the level, leaving out the bonuses whose object IDs are in `collected`.
fn spawn_objects_except(
    commands: &mut Commands,
    level: &Level,
    layouts: &mut Assets<TextureAtlasLayout>,
    images: &Assets<Image>,
    collected: &HashSet<u32>,
) -> Result<(), String> {
    let prepared_layouts: Vec<_> = level
        .map
        .tilesets
        .iter()
        .map(Tileset::atlas_layout)
        .collect();
    let masks = prepare_masks(level, images, &prepared_layouts)?;
    let mut animations = HashMap::new();
    for (tileset_index, tileset) in level.map.tilesets.iter().enumerate() {
        for tile in &tileset.tiles {
            if let Some(frames) = &tile.animation {
                let clip = AnimationClip::new(frames)
                    .map_err(|error| format!("tile {}: {error}", tile.id))?;
                animations.insert((tileset_index, tile.id as usize), Arc::new(clip));
            }
        }
    }
    let atlas_layouts: Vec<_> = prepared_layouts
        .into_iter()
        .map(|layout| layout.map(|layout| layouts.add(layout)))
        .collect();

    for layer in &level.map.layers {
        for object in &layer.objects {
            let Some((tileset_index, tile)) = level.map.tileset_for(object.gid) else {
                return Err(format!("validated object {} has an unknown GID", object.id));
            };
            let kind = ObjectKind::from_gid(object.gid);
            let is_player = kind == Some(ObjectKind::Player);
            if !is_player && (!layer.visible || !object.visible) {
                continue;
            }
            if kind == Some(ObjectKind::Bonus) && collected.contains(&object.id) {
                continue;
            }
            let player = if is_player {
                Some(Player::from_frame(tile).ok_or_else(|| {
                    format!("object {} has unsupported player frame {tile}", object.id)
                })?)
            } else {
                None
            };
            let image = level.images[tileset_index].clone();
            let animation = animations.get(&(tileset_index, tile));
            let frame = animation.map_or(tile, |clip| clip.first_frame());
            let mut sprite = if let Some(layout) = &atlas_layouts[tileset_index] {
                Sprite::from_atlas_image(
                    image,
                    TextureAtlas {
                        layout: layout.clone(),
                        index: frame,
                    },
                )
            } else {
                Sprite::from_image(image)
            };
            sprite.custom_size = Some(Vec2::new(object.width, object.height));
            let center = tiled_center(
                object.x + layer.x + layer.offsetx,
                object.y + layer.y + layer.offsety,
                object.width,
                object.height,
            );
            let depth = if is_player {
                sprite_depth(center)
            } else if layer.name == "background" {
                -100.0
            } else if matches!(kind, Some(ObjectKind::Grass | ObjectKind::Ice)) {
                -10.0
            } else {
                sprite_depth(center)
            };
            let depth_follows_position = layer.name != "background"
                && !matches!(kind, Some(ObjectKind::Grass | ObjectKind::Ice));
            let mut entity = commands.spawn((
                LevelObject,
                ObjectId(object.id),
                Name::new(format!("{} ({})", object.name, object.id)),
                sprite,
                Transform::from_translation(center.extend(depth)),
            ));
            if let Some(mask) = &masks[tileset_index] {
                entity.insert(Collider(mask.clone()));
            }
            match kind {
                Some(ObjectKind::Ice) => {
                    entity.insert(Ice);
                }
                Some(ObjectKind::Grass) => {
                    entity.insert(Grass);
                }
                Some(ObjectKind::Finish) => {
                    entity.insert(Finish);
                }
                Some(ObjectKind::Bonus) => {
                    entity.insert(Bonus {
                        score: object.bonus_score()?,
                        acceleration: object.bonus_xlrt()?,
                        lives: object.bonus_life()?,
                    });
                }
                Some(ObjectKind::Player) | None => {}
            }
            if let Some(clip) = animation {
                entity.insert(TileAnimation::new(clip.clone()));
            }
            if let Some(player) = player {
                entity.insert(player);
            } else if let Some(world) = object.velocity()? {
                entity.insert(SpriteVelocity {
                    world,
                    depth_follows_position,
                });
            }
        }
    }
    Ok(())
}

fn prepare_masks(
    level: &Level,
    images: &Assets<Image>,
    layouts: &[Option<TextureAtlasLayout>],
) -> Result<Vec<Option<Arc<MaskAtlas>>>, String> {
    level
        .map
        .tilesets
        .iter()
        .enumerate()
        .map(|(index, tileset)| {
            let Some(layout) = &layouts[index] else {
                return Ok(None);
            };
            let path = tileset
                .mask_path()?
                .ok_or_else(|| format!("no mask path for '{}'", tileset.image))?;
            let image = images
                .get(&level.images[index])
                .ok_or_else(|| format!("atlas image '{}' is unavailable", tileset.image))?;
            let mask = level.masks[index]
                .as_ref()
                .and_then(|handle| images.get(handle))
                .ok_or_else(|| format!("mask '{}' is unavailable", path.display()))?;
            if image.size() != mask.size() {
                return Err(format!(
                    "mask '{}' dimensions {:?} do not match '{}' {:?}",
                    path.display(),
                    mask.size(),
                    tileset.image,
                    image.size()
                ));
            }
            let frames = &layout.textures[..tileset.tilecount as usize];
            let atlas = MaskAtlas::from_image(mask, frames)
                .map_err(|error| format!("mask '{}': {error}", path.display()))?;
            Ok(Some(Arc::new(atlas)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        asset::io::{
            AssetSourceBuilder, AssetSourceId,
            memory::{Dir, MemoryAssetReader},
        },
        image::{CompressedImageFormats, ImageLoader, ImageSampler, ImageType},
    };
    use std::time::{Duration, Instant};

    fn test_level(map: Map) -> (Level, Assets<Image>) {
        let mut assets = Assets::default();
        let load = |path: &Path| {
            let bytes = std::fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("assets")
                    .join(path),
            )
            .unwrap();
            Image::from_buffer(
                &bytes,
                ImageType::Extension("png"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::nearest(),
                RenderAssetUsages::MAIN_WORLD,
            )
            .unwrap()
        };
        let images = map
            .tilesets
            .iter()
            .map(|tileset| assets.add(load(Path::new(&tileset.image))))
            .collect();
        let masks = map
            .tilesets
            .iter()
            .map(|tileset| {
                tileset
                    .mask_path()
                    .unwrap()
                    .map(|path| assets.add(load(&path)))
            })
            .collect();
        (Level { map, images, masks }, assets)
    }

    fn spawn_test_level(map: Map) -> App {
        map.validate().unwrap();
        let (level, images) = test_level(map);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(crate::player::PlayerPlugin);
        let mut layouts = Assets::<TextureAtlasLayout>::default();
        spawn_objects(
            &mut app.world_mut().commands(),
            &level,
            &mut layouts,
            &images,
        )
        .unwrap();
        app.world_mut().flush();
        app
    }

    #[test]
    fn object_kind_is_resolved_from_stable_tiled_gids() {
        for gid in 2..=5 {
            assert_eq!(ObjectKind::from_gid(gid), Some(ObjectKind::Bonus));
        }
        assert_eq!(ObjectKind::from_gid(21), Some(ObjectKind::Finish));
        assert_eq!(ObjectKind::from_gid(22), Some(ObjectKind::Grass));
        assert_eq!(ObjectKind::from_gid(23), Some(ObjectKind::Ice));
        for gid in 42..=51 {
            assert_eq!(ObjectKind::from_gid(gid), Some(ObjectKind::Player));
        }
        for gid in [1, 6, 20, 24, 41, 52] {
            assert_eq!(ObjectKind::from_gid(gid), None);
        }
    }

    fn mask_pixel_center(
        level: &Level,
        images: &Assets<Image>,
        index: usize,
        frame: usize,
    ) -> Vec2 {
        let mask = images.get(level.masks[index].as_ref().unwrap()).unwrap();
        let rect = level.map.tilesets[index].atlas_layout().unwrap().textures[frame];
        let pixel = (0..rect.height())
            .flat_map(|y| (0..rect.width()).map(move |x| UVec2::new(x, y)))
            .find(|pixel| {
                let color = mask
                    .get_color_at(rect.min.x + pixel.x, rect.min.y + pixel.y)
                    .unwrap()
                    .to_srgba();
                color.red == 0.0 && color.green == 0.0 && color.blue == 0.0 && color.alpha == 1.0
            })
            .unwrap();
        Vec2::new(
            pixel.x as f32 + 0.5 - rect.width() as f32 / 2.0,
            rect.height() as f32 / 2.0 - pixel.y as f32 - 0.5,
        )
    }

    #[test]
    fn finish_marker_uses_gid_not_object_name_and_respects_visibility() {
        for hidden_layer in [false, true] {
            let mut map: Map =
                serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
            let layer = &mut map.layers[1];
            let finish = layer
                .objects
                .iter_mut()
                .find(|object| object.name == "finish")
                .unwrap();
            finish.name = "Finish".into();
            let finish_id = finish.id;
            let tree = layer
                .objects
                .iter_mut()
                .find(|object| object.name == "tree")
                .unwrap();
            tree.name = "finish".into();
            let hidden = layer
                .objects
                .iter_mut()
                .find(|object| object.name == "ice")
                .unwrap();
            hidden.name = "finish".into();
            hidden.visible = false;
            layer.visible = !hidden_layer;
            let mut app = spawn_test_level(map);
            let mut finishes = app.world_mut().query_filtered::<&Name, With<Finish>>();
            let names: Vec<_> = finishes.iter(app.world()).map(Name::as_str).collect();
            if hidden_layer {
                assert!(names.is_empty());
            } else {
                assert_eq!(names, vec![format!("Finish ({finish_id})")]);
            }
        }
    }

    #[test]
    fn exported_finish_mask_completes_level_after_player_movement() {
        use crate::{
            collision::{CollisionPlugin, PlayerCollisions},
            level_outcome::{LevelOutcomePlugin, LevelStatus},
        };
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let player_gid = map.tilesets.last().unwrap().firstgid;
        map.layers[1]
            .objects
            .retain(|object| object.name == "finish" || object.gid >= player_gid);
        map.layers[1]
            .objects
            .iter_mut()
            .find(|object| object.gid >= player_gid)
            .unwrap()
            .gid = player_gid + 7;
        map.validate().unwrap();
        let (level, images) = test_level(map);
        let finish_object = level.map.layers[1]
            .objects
            .iter()
            .find(|object| object.name == "finish")
            .unwrap();
        let (finish_index, finish_frame) = level.map.tileset_for(finish_object.gid).unwrap();
        let finish_pixel = mask_pixel_center(&level, &images, finish_index, finish_frame);
        let player_pixel = mask_pixel_center(&level, &images, level.map.tilesets.len() - 1, 7);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((
                crate::player::PlayerPlugin,
                CollisionPlugin,
                LevelOutcomePlugin,
            ));
        let mut layouts = Assets::default();
        spawn_objects(
            &mut app.world_mut().commands(),
            &level,
            &mut layouts,
            &images,
        )
        .unwrap();
        app.world_mut().flush();
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .unwrap();
        let finish = app
            .world_mut()
            .query_filtered::<Entity, With<Finish>>()
            .single(app.world())
            .unwrap();
        let finish_center = app
            .world()
            .get::<Transform>(finish)
            .unwrap()
            .translation
            .truncate();
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = (finish_center + finish_pixel - player_pixel - Vec2::X).extend(0.0);
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            *app.world().resource::<LevelStatus>(),
            LevelStatus::Succeeded
        );
        assert!(
            app.world()
                .resource::<PlayerCollisions>()
                .0
                .contains(&(player, finish))
        );
        assert!(app.world().get_entity(finish).is_ok());
        assert!(app.world().get_entity(player).is_ok());
    }

    #[test]
    fn marks_ice_by_gid_not_object_name() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let layer = &mut map.layers[1];
        let ice = layer
            .objects
            .iter_mut()
            .find(|object| object.id == 8)
            .unwrap();
        ice.name = "not_ice".into();
        let ice_id = ice.id;
        let object = layer
            .objects
            .iter_mut()
            .find(|object| object.name == "tree")
            .unwrap();
        object.name = "ice".into();
        layer
            .objects
            .iter_mut()
            .find(|object| object.id == 10)
            .unwrap()
            .visible = false;
        let mut app = spawn_test_level(map);
        let mut ice = app.world_mut().query_filtered::<&Name, With<Ice>>();
        let names: Vec<_> = ice.iter(app.world()).map(Name::as_str).collect();
        assert_eq!(names, vec![format!("not_ice ({ice_id})")]);
    }

    #[test]
    fn marks_grass_by_gid_not_object_name() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_15.json")).unwrap();
        let layer = &mut map.layers[1];
        let grass = layer
            .objects
            .iter_mut()
            .find(|object| object.gid == 22)
            .unwrap();
        grass.name = "not_grass".into();
        let grass_id = grass.id;
        let decoy = layer
            .objects
            .iter_mut()
            .find(|object| object.gid != 22)
            .unwrap();
        decoy.name = "grass".into();
        let mut app = spawn_test_level(map);
        let mut grass = app.world_mut().query_filtered::<&Name, With<Grass>>();
        let names: Vec<_> = grass.iter(app.world()).map(Name::as_str).collect();
        assert_eq!(names, vec![format!("not_grass ({grass_id})")]);
    }

    #[test]
    fn exported_ice_mask_selects_next_ticks_travel() {
        check_exported_terrain(
            include_str!("../assets/level_1.json"),
            "ice",
            1,
            Vec2::new(1.0, -2.0 / 3.0),
        );
    }

    #[test]
    fn exported_grass_mask_halves_next_ticks_speed() {
        check_exported_terrain(
            include_str!("../assets/level_15.json"),
            "grass",
            0,
            Vec2::new(0.5, 0.0),
        );
    }

    fn check_exported_terrain(json: &str, terrain_name: &str, frame: usize, movement: Vec2) {
        use crate::{collision::CollisionPlugin, grass::GrassPlugin, ice::IcePlugin};

        let mut map: Map = serde_json::from_str(json).unwrap();
        let player_gid = map.tilesets.last().unwrap().firstgid;
        let terrain_id = map.layers[1]
            .objects
            .iter()
            .find(|object| object.name == terrain_name)
            .unwrap()
            .id;
        map.layers[1]
            .objects
            .retain(|object| object.id == terrain_id || object.gid >= player_gid);
        map.layers[1]
            .objects
            .iter_mut()
            .find(|object| object.gid >= player_gid)
            .unwrap()
            .gid = player_gid + 7;
        map.validate().unwrap();
        let (level, images) = test_level(map);
        let player_start = mask_pixel_center(&level, &images, 4, frame)
            - mask_pixel_center(&level, &images, level.map.tilesets.len() - 1, 7)
            - Vec2::X;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((
                crate::player::PlayerPlugin,
                CollisionPlugin,
                IcePlugin,
                GrassPlugin,
            ));
        let mut layouts = Assets::default();
        spawn_objects(
            &mut app.world_mut().commands(),
            &level,
            &mut layouts,
            &images,
        )
        .unwrap();
        app.world_mut().flush();
        let terrain = app
            .world_mut()
            .query::<(Entity, &Name)>()
            .iter(app.world())
            .find(|(_, name)| name.as_str() == format!("{terrain_name} ({terrain_id})"))
            .map(|(entity, _)| entity)
            .unwrap();
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .entity_mut(terrain)
            .get_mut::<Transform>()
            .unwrap()
            .translation = Vec3::ZERO;
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Transform>()
            .unwrap()
            .translation = player_start.extend(0.0);
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));
        app.world_mut().run_schedule(FixedUpdate);
        let state = app.world().entity(player).get::<Player>().unwrap();
        assert_eq!(state.on_ice, terrain_name == "ice");
        assert_eq!(state.on_grass, terrain_name == "grass");
        let before = app
            .world()
            .entity(player)
            .get::<Transform>()
            .unwrap()
            .translation;
        app.world_mut().run_schedule(FixedUpdate);
        let after = app
            .world()
            .entity(player)
            .get::<Transform>()
            .unwrap()
            .translation;
        assert!(((after - before).truncate() - movement).length() < 0.00001);
    }

    #[test]
    fn validates_bonus_scores_as_signed_integers() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let bonus = map.layers[1]
            .objects
            .iter()
            .position(|object| object.id == 12)
            .unwrap();
        for value in [i64::MIN, -5, 0, 100, i64::MAX] {
            let property = map.layers[1].objects[bonus]
                .properties
                .iter_mut()
                .find(|property| property.name == "score")
                .unwrap();
            property.value = Value::from(value);
            assert_eq!(map.layers[1].objects[bonus].bonus_score().unwrap(), value);
            map.validate().unwrap();
        }
        for json in [
            r#"[{"name":"score","type":"string","value":"100"}]"#,
            r#"[{"name":"score","type":"int","value":9223372036854775808}]"#,
            r#"[{"name":"score","type":"int","value":10},{"name":"score","type":"int","value":20}]"#,
        ] {
            map.layers[1].objects[bonus].properties = serde_json::from_str(json).unwrap();
            let error = map.validate().unwrap_err();
            assert!(error.contains("object 12"), "{error}");
        }
    }

    #[test]
    fn validates_optional_bonus_xlrt_as_signed_integer() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let bonus = map.layers[1]
            .objects
            .iter()
            .position(|object| object.id == 12)
            .unwrap();
        if !map.layers[1].objects[bonus]
            .properties
            .iter()
            .any(|property| property.name == "xlrt")
        {
            map.layers[1].objects[bonus].properties.push(Property {
                name: "xlrt".into(),
                kind: "int".into(),
                value: Value::from(0),
            });
        }
        for value in [i64::MIN, -5, 0, 100, i64::MAX] {
            let property = map.layers[1].objects[bonus]
                .properties
                .iter_mut()
                .find(|property| property.name == "xlrt")
                .unwrap();
            property.value = Value::from(value);
            assert_eq!(map.layers[1].objects[bonus].bonus_xlrt().unwrap(), value);
            map.validate().unwrap();
        }
        map.layers[1].objects[bonus]
            .properties
            .retain(|property| property.name != "xlrt");
        assert_eq!(map.layers[1].objects[bonus].bonus_xlrt().unwrap(), 0);
        map.validate().unwrap();

        for json in [
            r#"[{"name":"score","type":"int","value":100},{"name":"xlrt","type":"float","value":1}]"#,
            r#"[{"name":"score","type":"int","value":100},{"name":"xlrt","type":"int","value":9223372036854775808}]"#,
            r#"[{"name":"score","type":"int","value":100},{"name":"xlrt","type":"int","value":1},{"name":"xlrt","type":"int","value":2}]"#,
        ] {
            map.layers[1].objects[bonus].properties = serde_json::from_str(json).unwrap();
            let error = map.validate().unwrap_err();
            assert!(error.contains("object 12"), "{error}");
        }
    }

    #[test]
    fn validates_optional_bonus_life_as_signed_integer() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let bonus = map.layers[1]
            .objects
            .iter()
            .position(|object| object.id == 12)
            .unwrap();
        if !map.layers[1].objects[bonus]
            .properties
            .iter()
            .any(|property| property.name == "life")
        {
            map.layers[1].objects[bonus].properties.push(Property {
                name: "life".into(),
                kind: "int".into(),
                value: Value::from(0),
            });
        }
        for value in [i64::MIN, -5, 0, 1, i64::MAX] {
            let property = map.layers[1].objects[bonus]
                .properties
                .iter_mut()
                .find(|property| property.name == "life")
                .unwrap();
            property.value = Value::from(value);
            assert_eq!(map.layers[1].objects[bonus].bonus_life().unwrap(), value);
            map.validate().unwrap();
        }
        map.layers[1].objects[bonus]
            .properties
            .retain(|property| property.name != "life");
        assert_eq!(map.layers[1].objects[bonus].bonus_life().unwrap(), 0);
        map.validate().unwrap();
        for json in [
            r#"[{"name":"life","type":"float","value":1}]"#,
            r#"[{"name":"life","type":"int","value":9223372036854775808}]"#,
            r#"[{"name":"life","type":"int","value":1},{"name":"life","type":"int","value":2}]"#,
        ] {
            map.layers[1].objects[bonus].properties = serde_json::from_str(json).unwrap();
            let error = map.validate().unwrap_err();
            assert!(error.contains("object 12"), "{error}");
        }
    }

    #[test]
    fn bonus_components_use_each_objects_score_and_preserve_session_score() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let source: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let mut second = source
            .layers
            .into_iter()
            .flat_map(|layer| layer.objects)
            .find(|object| object.id == 12)
            .unwrap();
        second.id = 999;
        second
            .properties
            .iter_mut()
            .find(|property| property.name == "score")
            .unwrap()
            .value = Value::from(-9);
        for (name, value) in [("xlrt", 20), ("life", 3)] {
            if let Some(property) = second
                .properties
                .iter_mut()
                .find(|property| property.name == name)
            {
                property.value = Value::from(value);
            } else {
                second.properties.push(Property {
                    name: name.into(),
                    kind: "int".into(),
                    value: Value::from(value),
                });
            }
        }
        map.layers[1]
            .objects
            .iter_mut()
            .find(|object| object.id == 12)
            .unwrap()
            .properties
            .retain(|property| property.name != "xlrt" && property.name != "life");
        map.layers[1].objects.push(second);
        map.layers[0].objects[0].name = "chocolate".into();
        map.validate().unwrap();
        let (level, images) = test_level(map);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::collision::PlayerCollisions>()
            .add_plugins(crate::bonus::BonusPlugin);
        app.world_mut().resource_mut::<crate::bonus::Score>().0 = 42;
        app.world_mut()
            .resource_mut::<crate::bonus::AccelerationCredits>()
            .0 = 11;
        app.world_mut().resource_mut::<crate::bonus::Lives>().0 = 5;
        let mut layouts = Assets::<TextureAtlasLayout>::default();
        spawn_objects(
            &mut app.world_mut().commands(),
            &level,
            &mut layouts,
            &images,
        )
        .unwrap();
        app.world_mut().flush();
        let mut query = app.world_mut().query::<(&Name, Option<&Bonus>)>();
        let scores: Vec<_> = query
            .iter(app.world())
            .filter_map(|(name, bonus)| {
                if name.as_str() == "chocolate (1)" {
                    assert!(bonus.is_none());
                }
                bonus.map(|bonus| (bonus.score, bonus.acceleration, bonus.lives))
            })
            .collect();
        assert_eq!(scores, vec![(100, 0, 0), (-9, 20, 3)]);
        assert_eq!(app.world().resource::<crate::bonus::Score>().0, 42);
        assert_eq!(
            app.world()
                .resource::<crate::bonus::AccelerationCredits>()
                .0,
            11
        );
        assert_eq!(app.world().resource::<crate::bonus::Lives>().0, 5);
        spawn_objects(
            &mut app.world_mut().commands(),
            &level,
            &mut layouts,
            &images,
        )
        .unwrap();
        app.world_mut().flush();
        assert_eq!(app.world().resource::<crate::bonus::Score>().0, 42);
        assert_eq!(
            app.world()
                .resource::<crate::bonus::AccelerationCredits>()
                .0,
            11
        );
        assert_eq!(app.world().resource::<crate::bonus::Lives>().0, 5);
    }

    #[test]
    fn collects_exported_bonus_with_its_real_mask_and_score() {
        use crate::{
            bonus::{AccelerationCredits, BonusPlugin, Lives, Score},
            collision::CollisionPlugin,
            score_display::ScoreDisplayPlugin,
        };

        let mut map: Map = serde_json::from_str(include_str!("../assets/level_7.json")).unwrap();
        let player_firstgid = map.tilesets.last().unwrap().firstgid;
        let player_gid = player_firstgid + 7;
        let layer = &mut map.layers[1];
        layer.objects.retain(|object| {
            object.id == 24 || (player_firstgid..player_firstgid + 10).contains(&object.gid)
        });
        layer
            .objects
            .iter_mut()
            .find(|object| (player_firstgid..player_firstgid + 10).contains(&object.gid))
            .unwrap()
            .gid = player_gid;
        map.validate().unwrap();
        let (level, images) = test_level(map);
        let find_pixel = |tileset_index: usize, frame: usize| {
            let tileset = &level.map.tilesets[tileset_index];
            let mask = images
                .get(level.masks[tileset_index].as_ref().unwrap())
                .unwrap();
            let rect = tileset.atlas_layout().unwrap().textures[frame];
            for y in 0..rect.height() {
                for x in 0..rect.width() {
                    let color = mask
                        .get_color_at(rect.min.x + x, rect.min.y + y)
                        .unwrap()
                        .to_srgba();
                    if color.red == 0.0
                        && color.green == 0.0
                        && color.blue == 0.0
                        && color.alpha == 1.0
                    {
                        return Vec2::new(
                            x as f32 + 0.5 - rect.width() as f32 / 2.0,
                            rect.height() as f32 / 2.0 - y as f32 - 0.5,
                        );
                    }
                }
            }
            panic!("expected an opaque mask pixel");
        };
        let player_local = find_pixel(level.map.tilesets.len() - 1, 7);
        let bonus_local = find_pixel(1, 2);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((
                crate::player::PlayerPlugin,
                CollisionPlugin,
                BonusPlugin,
                ScoreDisplayPlugin,
            ));
        app.update();
        let mut layouts = Assets::default();
        spawn_objects(
            &mut app.world_mut().commands(),
            &level,
            &mut layouts,
            &images,
        )
        .unwrap();
        app.world_mut().flush();
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .unwrap();
        let bonus = app
            .world_mut()
            .query_filtered::<Entity, With<Bonus>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .entity_mut(bonus)
            .get_mut::<Transform>()
            .unwrap()
            .translation = Vec3::ZERO;
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Transform>()
            .unwrap()
            .translation = (bonus_local - player_local - Vec2::X).extend(0.0);
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));

        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().run_schedule(Update);
        assert_eq!(app.world().resource::<Score>().0, 100);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 0);
        assert_eq!(app.world().resource::<Lives>().0, 4);
        let mut texts: Vec<_> = app
            .world_mut()
            .query::<&Text2d>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect();
        texts.sort();
        assert_eq!(texts, vec!["0", "100", "4"]);
        assert!(app.world().get_entity(bonus).is_err());
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Score>().0, 100);
        assert_eq!(app.world().resource::<AccelerationCredits>().0, 0);
        assert_eq!(app.world().resource::<Lives>().0, 4);
    }

    #[test]
    fn rejects_missing_or_duplicate_players() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let player = map.layers[1].objects.pop().unwrap();
        assert_eq!(player.gid, 47);
        assert!(
            map.validate()
                .unwrap_err()
                .contains("expected exactly one player object, found 0")
        );
        map.layers[1].objects.push(player);
        let mut another: Map =
            serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let mut player = another.layers[1].objects.pop().unwrap();
        player.visible = false;
        map.layers[0].visible = false;
        map.layers[0].objects.push(player);
        assert!(
            map.validate()
                .unwrap_err()
                .contains("expected exactly one player object, found 2")
        );
    }

    #[test]
    fn rejects_gids_outside_the_player_frame_range() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        map.tilesets.last_mut().unwrap().tilecount = 11;
        map.layers[1].objects.last_mut().unwrap().gid = 52;
        assert!(
            map.validate()
                .unwrap_err()
                .contains("expected exactly one player object, found 0")
        );
    }

    #[test]
    fn spawns_player_from_resolved_gid_geometry_and_frame() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        map.layers[0].objects[0].name = "player".into();
        let layer = &mut map.layers[1];
        layer.x = 3.0;
        layer.y = 4.0;
        layer.offsetx = 5.0;
        layer.offsety = 6.0;
        let player = layer.objects.last_mut().unwrap();
        player.gid = 49;
        player.name = "grass".into();
        player.x = 120.0;
        player.y = 140.0;
        player.width = 40.0;
        player.height = 70.0;
        let expected = tiled_center(128.0, 150.0, 40.0, 70.0);
        let mut app = spawn_test_level(map);
        let mut players = app
            .world_mut()
            .query_filtered::<(&Transform, &Sprite), With<Player>>();
        let (transform, sprite) = players.single(app.world()).unwrap();
        assert_eq!(
            transform.translation,
            expected.extend(sprite_depth(expected))
        );
        assert_eq!(sprite.custom_size, Some(Vec2::new(40.0, 70.0)));
        assert_eq!(sprite.texture_atlas.as_ref().unwrap().index, 7);
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs_f64(1.0 / 60.0));

        app.world_mut().run_schedule(FixedUpdate);

        let (transform, sprite) = players.single(app.world()).unwrap();
        assert_eq!(transform.translation.x, expected.x + 1.0);
        assert_eq!(transform.translation.y, expected.y);
        assert_eq!(sprite.texture_atlas.as_ref().unwrap().index, 7);
    }

    #[test]
    fn spawns_hidden_player_without_spawning_hidden_scenery() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        map.layers[0].visible = false;
        map.layers[1].visible = false;
        map.layers[1].name = "background".into();
        map.layers[1].objects.last_mut().unwrap().visible = false;
        let mut app = spawn_test_level(map);
        let mut players = app.world_mut().query_filtered::<&Transform, With<Player>>();
        let transform = players.single(app.world()).unwrap();
        let expected = tiled_center(50.0, 84.0, 35.0, 64.0);
        assert_eq!(
            transform.translation,
            expected.extend(sprite_depth(expected))
        );
        let mut sprites = app.world_mut().query::<&Sprite>();
        assert_eq!(sprites.iter(app.world()).count(), 1);
    }

    #[test]
    fn all_exported_levels_parse_and_validate() {
        for index in 1..=LAST_LEVEL {
            let path = format!(
                "{}/assets/{}",
                env!("CARGO_MANIFEST_DIR"),
                level_path(index)
            );
            let contents = std::fs::read_to_string(&path).unwrap();
            let map: Map = serde_json::from_str(&contents).unwrap();
            map.validate()
                .unwrap_or_else(|error| panic!("{path}: {error}"));
            for tileset in &map.tilesets {
                assert!(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("assets")
                        .join(&tileset.image)
                        .is_file()
                );
            }
            let (level, images) = test_level(map);
            let layouts: Vec<_> = level
                .map
                .tilesets
                .iter()
                .map(Tileset::atlas_layout)
                .collect();
            let masks = prepare_masks(&level, &images, &layouts).unwrap();
            assert!(masks[0].is_none());
            assert!(masks[1..].iter().all(Option::is_some));
        }
    }

    #[test]
    fn validates_animation_definitions() {
        let original = include_str!("../assets/level_1.json");
        for (tileset_index, definitions, expected) in [
            (6, r#"[{"id":0,"animation":[]}]"#, "no frames"),
            (
                6,
                r#"[{"id":0,"animation":[{"tileid":0,"duration":0}]}]"#,
                "duration must be positive",
            ),
            (
                6,
                r#"[{"id":0,"animation":[{"tileid":6,"duration":1}]}]"#,
                "outside the tileset",
            ),
            (6, r#"[{"id":6}]"#, "invalid or duplicate tile ID"),
            (6, r#"[{"id":0},{"id":0}]"#, "invalid or duplicate tile ID"),
            (
                0,
                r#"[{"id":0,"animation":[{"tileid":0,"duration":1}]}]"#,
                "unsupported animation",
            ),
            (
                7,
                r#"[{"id":0,"animation":[{"tileid":0,"duration":1}]}]"#,
                "unsupported animation",
            ),
        ] {
            let mut map: Map = serde_json::from_str(original).unwrap();
            map.tilesets[tileset_index].tiles = serde_json::from_str(definitions).unwrap();
            assert!(
                map.validate().unwrap_err().contains(expected),
                "{definitions}: {expected}"
            );
        }

        let mut map: Map = serde_json::from_str(original).unwrap();
        for tileset in &mut map.tilesets {
            tileset.tiles.clear();
        }
        map.validate().unwrap();
    }

    #[test]
    fn spawns_animated_objects_at_first_frame_and_leaves_static_objects_alone() {
        let map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let mut app = spawn_test_level(map);
        let mut sprites = app
            .world_mut()
            .query::<(&Name, &Sprite, Option<&TileAnimation>)>();
        let mut found_groomer = false;
        let mut found_static = false;
        for (name, sprite, animation) in sprites.iter(app.world()) {
            if name.as_str().starts_with("snow_groomer_right (") {
                assert!(animation.is_some());
                assert_eq!(sprite.texture_atlas.as_ref().unwrap().index, 5);
                found_groomer = true;
            } else if name.as_str().starts_with("tree (") {
                assert!(animation.is_none());
                assert_eq!(sprite.texture_atlas.as_ref().unwrap().index, 0);
                found_static = true;
            }
        }
        assert!(found_groomer && found_static);
    }

    #[test]
    fn exported_groomer_animation_plays_in_order() {
        let map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let mut app = spawn_test_level(map);
        app.add_plugins(crate::animation::TileAnimationPlugin);
        let mut animated = app
            .world_mut()
            .query_filtered::<(Entity, &Name), With<TileAnimation>>();
        let groomer = animated
            .iter(app.world())
            .find(|(_, name)| name.as_str().starts_with("snow_groomer_right ("))
            .unwrap()
            .0;
        for expected in [4, 3, 5] {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(Duration::from_millis(500));
            app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(
                app.world()
                    .entity(groomer)
                    .get::<Sprite>()
                    .unwrap()
                    .texture_atlas
                    .as_ref()
                    .unwrap()
                    .index,
                expected
            );
        }
    }

    #[test]
    fn mask_errors_prevent_partial_spawning() {
        let map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let (mut level, mut images) = test_level(map);
        let mut world = World::new();
        let mut layouts = Assets::default();
        let mask_handle = level.masks[1].take().unwrap();
        let error =
            spawn_objects(&mut world.commands(), &level, &mut layouts, &images).unwrap_err();
        assert!(error.contains("bonus_sprites_mask.png"));
        assert!(error.contains("unavailable"));
        world.flush();
        assert_eq!(world.query::<&Sprite>().iter(&world).count(), 0);

        images.insert(mask_handle.id(), Image::default()).unwrap();
        level.masks[1] = Some(mask_handle);
        let error =
            spawn_objects(&mut world.commands(), &level, &mut layouts, &images).unwrap_err();
        assert!(error.contains("dimensions"));
        world.flush();
        assert_eq!(world.query::<&Sprite>().iter(&world).count(), 0);

        level.map.tilesets[1].tilewidth = 1000;
        let handle = level.masks[1].as_ref().unwrap();
        let image = images.get(&level.images[1]).unwrap().clone();
        images.insert(handle.id(), image).unwrap();
        let error =
            spawn_objects(&mut world.commands(), &level, &mut layouts, &images).unwrap_err();
        assert!(error.contains("frame"));
        world.flush();
        assert_eq!(world.query::<&Sprite>().iter(&world).count(), 0);
    }

    #[test]
    fn spawns_shared_colliders_for_all_atlas_sprites_but_not_background() {
        let map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let mut app = spawn_test_level(map);
        let mut sprites = app.world_mut().query::<(&Sprite, Option<&Collider>)>();
        let mut fence_masks = Vec::new();
        for (sprite, collider) in sprites.iter(app.world()) {
            assert_eq!(sprite.texture_atlas.is_some(), collider.is_some());
            if sprite
                .texture_atlas
                .as_ref()
                .is_some_and(|atlas| atlas.index == 7)
            {
                fence_masks.push(&collider.unwrap().0);
            }
        }
        assert!(fence_masks.len() >= 2);
        assert!(Arc::ptr_eq(fence_masks[0], fence_masks[1]));
    }

    #[test]
    fn background_is_unmasked_with_legacy_and_tiled_columns() {
        for columns in [0, 1] {
            let mut map: Map =
                serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
            map.tilesets[0].columns = columns;
            let mut app = spawn_test_level(map);
            let mut sprites = app
                .world_mut()
                .query::<(&Name, &Sprite, Option<&Collider>)>();
            let sprites: HashMap<_, _> = sprites
                .iter(app.world())
                .map(|(name, sprite, collider)| {
                    (
                        name.as_str(),
                        (sprite.texture_atlas.is_some(), collider.is_some()),
                    )
                })
                .collect();
            assert_eq!(sprites["background (1)"], (false, false));
            assert_eq!(sprites["finish (13)"], (true, true));
        }

        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        map.tilesets[0].tilecount = 2;
        assert!(map.validate().unwrap_err().contains("invalid tileset"));
    }

    #[test]
    fn asset_pipeline_requires_decodable_masks_before_spawning() {
        for mode in ["valid", "missing", "invalid"] {
            let directory = Dir::default();
            directory.insert_asset_text(
                Path::new("level_1.json"),
                include_str!("../assets/level_1.json"),
            );
            directory.insert_asset_text(
                Path::new("level_2.json"),
                include_str!("../assets/level_2.json"),
            );
            let map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
            for tileset in &map.tilesets {
                let paths = std::iter::once(PathBuf::from(&tileset.image))
                    .chain(tileset.mask_path().unwrap());
                for path in paths {
                    if path == Path::new("player_mask.png") && mode != "valid" {
                        if mode == "invalid" {
                            directory.insert_asset(&path, b"not a PNG".to_vec());
                        }
                        continue;
                    }
                    let bytes = std::fs::read(
                        Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("assets")
                            .join(&path),
                    )
                    .unwrap();
                    directory.insert_asset(&path, bytes);
                }
            }
            let reader = MemoryAssetReader { root: directory };
            let mut app = App::new();
            app.register_asset_source(
                AssetSourceId::Default,
                AssetSourceBuilder::new(move || Box::new(reader.clone())),
            )
            .add_plugins((
                MinimalPlugins,
                AssetPlugin {
                    watch_for_changes_override: Some(false),
                    use_asset_processor_override: Some(false),
                    ..default()
                },
                ImagePlugin::default_nearest(),
            ))
            .register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE))
            .init_asset::<TextureAtlasLayout>()
            .add_plugins(LevelPlugin);
            app.finish();
            app.cleanup();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                app.update();
                if app.world().resource::<LoadingLevel>().finished {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "{mode}: level loading did not finish"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            let sprite_count = app.world_mut().query::<&Sprite>().iter(app.world()).count();
            if mode == "valid" {
                assert_eq!(
                    sprite_count,
                    map.layers
                        .iter()
                        .map(|layer| layer.objects.len())
                        .sum::<usize>()
                );

                let mut players = app
                    .world_mut()
                    .query_filtered::<(Entity, &Transform), With<Player>>();
                let (old_player, transform) = players.single(app.world()).unwrap();
                let start = transform.translation;
                app.world_mut()
                    .get_mut::<Transform>(old_player)
                    .unwrap()
                    .translation += Vec3::new(50.0, -20.0, 0.0);
                let bystander = app.world_mut().spawn(Transform::default()).id();
                app.world_mut().write_message(RestartLevel);
                app.update();
                assert_eq!(
                    app.world_mut().query::<&Sprite>().iter(app.world()).count(),
                    sprite_count
                );
                assert!(app.world().get_entity(old_player).is_err());
                assert!(app.world().get_entity(bystander).is_ok());
                let (_, transform) = players.single(app.world()).unwrap();
                assert_eq!(transform.translation, start);

                let mut bonuses = app.world_mut().query_filtered::<&ObjectId, With<Bonus>>();
                let bonus_ids: Vec<_> = bonuses.iter(app.world()).map(|id| id.0).collect();
                assert_eq!(bonus_ids, [12]);
                app.world_mut()
                    .insert_resource(CollectedBonuses(HashSet::from([12])));
                app.world_mut().write_message(RestartLevel);
                app.update();
                assert_eq!(bonuses.iter(app.world()).count(), 0);
                assert_eq!(
                    app.world_mut().query::<&Sprite>().iter(app.world()).count(),
                    sprite_count - 1
                );
                assert_eq!(players.iter(app.world()).count(), 1);
                assert!(app.world().resource::<LoadingLevel>().finished);

                let level_1_player = players.single(app.world()).unwrap().0;
                app.world_mut().write_message(LoadLevel(2));
                loop {
                    app.update();
                    if app.world().resource::<LoadingLevel>().finished {
                        break;
                    }
                    assert!(Instant::now() < deadline, "level 2 did not load");
                    std::thread::sleep(Duration::from_millis(1));
                }
                assert_eq!(*app.world().resource::<CurrentLevel>(), CurrentLevel(2));
                assert!(app.world().resource::<CollectedBonuses>().0.is_empty());
                assert!(app.world().get_entity(level_1_player).is_err());
                assert!(app.world().get_entity(bystander).is_ok());
                let level_2: Map =
                    serde_json::from_str(include_str!("../assets/level_2.json")).unwrap();
                assert_eq!(
                    app.world_mut()
                        .query_filtered::<(), With<LevelObject>>()
                        .iter(app.world())
                        .count(),
                    level_2
                        .layers
                        .iter()
                        .map(|layer| layer.objects.len())
                        .sum::<usize>()
                );
                assert_eq!(players.iter(app.world()).count(), 1);
                let loading = app.world().resource::<LoadingLevel>();
                let level = app
                    .world()
                    .resource::<Assets<Level>>()
                    .get(&loading.handle)
                    .unwrap();
                let images = app.world().resource::<Assets<Image>>();
                for mask in level.masks.iter().flatten() {
                    assert_eq!(
                        images.get(mask).unwrap().asset_usage,
                        RenderAssetUsages::MAIN_WORLD
                    );
                }
            } else {
                assert_eq!(sprite_count, 0, "{mode}");
                let loading = app.world().resource::<LoadingLevel>();
                assert!(
                    matches!(
                        app.world()
                            .resource::<AssetServer>()
                            .get_recursive_dependency_load_state(&loading.handle),
                        Some(RecursiveDependencyLoadState::Failed(_)),
                    ),
                    "{mode}: expected mask dependency failure"
                );
            }
        }
    }

    #[test]
    fn resolves_atlas_gids_and_rejects_gaps() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        assert_eq!(map.tileset_for(1), Some((0, 0)));
        assert_eq!(map.tileset_for(13), Some((2, 7)));
        map.tilesets[2].tilecount = 15;
        assert_eq!(map.tileset_for(20), Some((2, 14)));
        map.tilesets[2].tilecount = 14;
        assert_eq!(map.tileset_for(20), None);
        assert_eq!(map.tileset_for(39), Some((6, 3)));
        assert_eq!(map.tileset_for(1000), None);
    }

    #[test]
    fn reads_modern_properties_and_rejects_legacy() {
        assert!(serde_json::from_str::<Vec<Property>>(r#"{"score":100}"#).is_err());
        let properties: Vec<Property> =
            serde_json::from_str(r#"[{"name":"score","type":"int","value":100}]"#).unwrap();
        assert_eq!(properties[0].name, "score");
        assert_eq!(properties[0].kind, "int");
        assert_eq!(properties[0].value, 100);
        properties[0].validate().unwrap();
    }

    #[test]
    fn validates_property_names_and_types() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        for properties in [
            r#"[{"name":"score","type":"int","value":"100"}]"#,
            r#"[{"name":"","type":"int","value":100}]"#,
            r#"[{"name":"score","type":"int","value":100},{"name":"score","type":"int","value":200}]"#,
        ] {
            map.layers[0].objects[0].properties = serde_json::from_str(properties).unwrap();
            assert!(map.validate().is_err());
        }
    }

    #[test]
    fn validates_velocity_pairs_and_values() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let object = &mut map.layers[0].objects[0];
        for properties in [
            r#"[{"name":"vx","type":"float","value":1}]"#,
            r#"[{"name":"vy","type":"float","value":1}]"#,
            r#"[{"name":"vx","type":"int","value":1},{"name":"vy","type":"float","value":0}]"#,
            r#"[{"name":"vx","type":"float","value":1e100},{"name":"vy","type":"float","value":0}]"#,
            r#"[{"name":"vx","type":"float","value":"1"},{"name":"vy","type":"float","value":0}]"#,
        ] {
            object.properties = serde_json::from_str(properties).unwrap();
            assert!(object.velocity().is_err(), "{properties}");
        }
        object.properties = serde_json::from_str(
            r#"[{"name":"vx","type":"float","value":-2},{"name":"vy","type":"float","value":3}]"#,
        )
        .unwrap();
        assert_eq!(object.velocity().unwrap(), Some(Vec2::new(-2.0, -3.0)));
        map.validate().unwrap();
        map.layers[0].objects[0].properties.pop();
        assert!(
            map.validate()
                .unwrap_err()
                .contains("velocity requires both")
        );
    }

    #[test]
    fn level_velocities_move_sprites_from_initial_positions_and_preserve_depth_rules() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        let properties = || {
            serde_json::from_str(
                r#"[{"name":"vx","type":"float","value":60},{"name":"vy","type":"float","value":-120}]"#,
            )
            .unwrap()
        };
        map.layers[0].objects[0].properties = properties();
        map.layers[1]
            .objects
            .iter_mut()
            .find(|o| o.id == 10)
            .unwrap()
            .properties = properties();
        map.layers[1]
            .objects
            .iter_mut()
            .find(|o| o.id == 3)
            .unwrap()
            .properties = serde_json::from_str(
            r#"[{"name":"vx","type":"float","value":0},{"name":"vy","type":"float","value":0}]"#,
        )
        .unwrap();
        map.layers[1].objects.last_mut().unwrap().properties = properties();

        let mut app = spawn_test_level(map);
        app.add_systems(FixedUpdate, move_level_sprites.in_set(LevelSpriteMovement));
        let mut query = app.world_mut().query::<(Entity, &Name, &Transform)>();
        let sprites: HashMap<_, _> = query
            .iter(app.world())
            .map(|(entity, name, transform)| {
                (name.as_str().to_owned(), (entity, transform.translation))
            })
            .collect();
        let (groomer, groomer_start) = sprites["snow_groomer_right (11)"];
        let (background, background_start) = sprites["background (1)"];
        let (ice, ice_start) = sprites["ice (10)"];
        let (stationary, stationary_start) = sprites["fence_old_135 (2)"];
        let (zero_velocity, zero_velocity_start) = sprites["fence_old_135 (3)"];
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .unwrap();
        let player_start = app
            .world()
            .entity(player)
            .get::<Transform>()
            .unwrap()
            .translation;
        assert!(app.world().entity(player).get::<SpriteVelocity>().is_none());
        assert_eq!(
            groomer_start.truncate(),
            tiled_center(292.0, 169.0, 64.0, 64.0)
        );

        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs(1));
        app.world_mut().run_schedule(FixedUpdate);
        let position = |entity: Entity| {
            app.world()
                .entity(entity)
                .get::<Transform>()
                .unwrap()
                .translation
        };
        let groomer_position = position(groomer);
        assert!((groomer_position.x - (groomer_start.x - 20.0)).abs() < 0.0001);
        assert!((groomer_position.y - (groomer_start.y - 20.0)).abs() < 0.0001);
        assert_eq!(
            groomer_position.z,
            sprite_depth(groomer_position.truncate())
        );
        assert_eq!(
            position(background),
            background_start + Vec3::new(60.0, 120.0, 0.0)
        );
        assert_eq!(position(ice), ice_start + Vec3::new(60.0, 120.0, 0.0));
        assert_eq!(position(stationary), stationary_start);
        assert_eq!(position(zero_velocity), zero_velocity_start);
        let player_position = position(player);
        assert_eq!(
            player_position.truncate(),
            player_start.truncate() + Vec2::new(60.0, -40.0)
        );
        assert_eq!(player_position.z, sprite_depth(player_position.truncate()));

        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(Duration::from_secs(120));
        app.world_mut().run_schedule(FixedUpdate);
        let position = app
            .world()
            .entity(groomer)
            .get::<Transform>()
            .unwrap()
            .translation;
        assert!((position.x - (groomer_position.x - 2400.0)).abs() < 0.001);
        assert!((position.y - (groomer_position.y - 2400.0)).abs() < 0.001);
    }

    #[test]
    fn rejects_unknown_gids_and_flips() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        map.layers[0].objects[0].gid = 1000;
        assert!(map.validate().unwrap_err().contains("unknown GID"));
        map.layers[0].objects[0].gid = 0x8000_0001;
        assert!(map.validate().unwrap_err().contains("tile flips"));
    }
}
