use std::{collections::HashSet, path::Path};

use bevy::{
    asset::{AssetLoader, LoadContext, LoadState, RecursiveDependencyLoadState, io::Reader},
    prelude::*,
};
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

use crate::{sprite_depth, tiled_center};

pub struct LevelPlugin;

impl Plugin for LevelPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<Level>()
            .init_asset_loader::<LevelLoader>()
            .add_systems(Startup, load_level)
            .add_systems(Update, spawn_level);
    }
}

#[derive(Asset, TypePath)]
struct Level {
    map: Map,
    #[dependency]
    images: Vec<Handle<Image>>,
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
        let directory = context.path().path().parent().unwrap_or(Path::new(""));
        let image_paths: Vec<_> = map
            .tilesets
            .iter()
            .map(|tileset| directory.join(&tileset.image))
            .collect();
        let images = image_paths
            .into_iter()
            .map(|path| context.load(path))
            .collect();
        Ok(Level { map, images })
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
                || (tileset.columns == 0 && tileset.tilecount != 1)
            {
                return Err(format!(
                    "invalid tileset starting at GID {}",
                    tileset.firstgid
                ));
            }
        }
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
                if object.gid & 0xf000_0000 != 0 {
                    return Err(format!("object {} uses unsupported tile flips", object.id));
                }
                if object.rotation != 0.0 || object.width <= 0.0 || object.height <= 0.0 {
                    return Err(format!("object {} has unsupported geometry", object.id));
                }
                if self.tileset_for(object.gid).is_none() {
                    return Err(format!(
                        "object {} has unknown GID {}",
                        object.id, object.gid
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Resource)]
struct LoadingLevel {
    handle: Handle<Level>,
    finished: bool,
}

fn load_level(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(LoadingLevel {
        handle: assets.load("level_1.json"),
        finished: false,
    });
}

fn spawn_level(
    mut commands: Commands,
    assets: Res<AssetServer>,
    levels: Res<Assets<Level>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut loading: ResMut<LoadingLevel>,
) {
    if loading.finished {
        return;
    }
    if let Some(LoadState::Failed(error)) = assets.get_load_state(&loading.handle) {
        error!("Could not load level_1.json: {error}");
        loading.finished = true;
        return;
    }
    if let Some(RecursiveDependencyLoadState::Failed(error)) =
        assets.get_recursive_dependency_load_state(&loading.handle)
    {
        error!("Could not load an image for level_1.json: {error}");
        loading.finished = true;
        return;
    }
    if !assets.is_loaded_with_dependencies(&loading.handle) {
        return;
    }
    let Some(level) = levels.get(&loading.handle) else {
        return;
    };

    let atlas_layouts: Vec<_> = level
        .map
        .tilesets
        .iter()
        .map(|tileset| {
            (tileset.columns > 0).then(|| {
                layouts.add(TextureAtlasLayout::from_grid(
                    UVec2::new(tileset.tilewidth, tileset.tileheight),
                    tileset.columns,
                    tileset.tilecount.div_ceil(tileset.columns),
                    Some(UVec2::splat(tileset.spacing)),
                    Some(UVec2::splat(tileset.margin)),
                ))
            })
        })
        .collect();

    for layer in &level.map.layers {
        if !layer.visible {
            continue;
        }
        for object in &layer.objects {
            if !object.visible {
                continue;
            }
            let Some((tileset_index, tile)) = level.map.tileset_for(object.gid) else {
                error!("Validated object {} has an unknown GID", object.id);
                loading.finished = true;
                return;
            };
            let image = level.images[tileset_index].clone();
            let mut sprite = if let Some(layout) = &atlas_layouts[tileset_index] {
                Sprite::from_atlas_image(
                    image,
                    TextureAtlas {
                        layout: layout.clone(),
                        index: tile,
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
            let depth = if layer.name == "background" {
                -100.0
            } else if object.name == "gras" || object.name == "ice" {
                -10.0
            } else {
                sprite_depth(center)
            };
            commands.spawn((
                Name::new(format!("{} ({})", object.name, object.id)),
                sprite,
                Transform::from_translation(center.extend(depth)),
            ));
        }
    }

    crate::player::spawn_player(&mut commands, &assets, &mut layouts);
    info!("Loaded level_1.json and spawned the player");
    loading.finished = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_exported_levels_parse_and_validate() {
        for index in 1..=19 {
            let path = format!("{}/assets/level_{index}.json", env!("CARGO_MANIFEST_DIR"));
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
        }
    }

    #[test]
    fn resolves_atlas_gids_and_rejects_gaps() {
        let map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        assert_eq!(map.tileset_for(1), Some((0, 0)));
        assert_eq!(map.tileset_for(13), Some((2, 7)));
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
    fn rejects_unknown_gids_and_flips() {
        let mut map: Map = serde_json::from_str(include_str!("../assets/level_1.json")).unwrap();
        map.layers[0].objects[0].gid = 20;
        assert!(map.validate().unwrap_err().contains("unknown GID"));
        map.layers[0].objects[0].gid = 0x8000_0001;
        assert!(map.validate().unwrap_err().contains("tile flips"));
    }
}
