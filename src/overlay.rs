use bevy::{
    prelude::*,
    sprite::Anchor,
    text::{LineBreak, TextBounds},
};

use crate::WIDTH;

pub struct OverlayPlugin;

impl Plugin for OverlayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OverlayMessage>()
            .add_systems(Startup, spawn_overlay)
            .add_systems(Update, update_overlay);
    }
}

/// Large message centered on top of the level, e.g. a countdown or "Game Over".
/// `None` hides the overlay.
#[derive(Resource, Default, Debug, Clone, PartialEq, Eq)]
pub(crate) struct OverlayMessage(pub(crate) Option<String>);

impl OverlayMessage {
    pub(crate) fn show(&mut self, text: impl Into<String>) {
        self.0 = Some(text.into());
    }

    pub(crate) fn hide(&mut self) {
        self.0 = None;
    }
}

#[derive(Component)]
struct OverlayText;

const OVERLAY_DEPTH: f32 = 100.0;

fn spawn_overlay(mut commands: Commands) {
    commands.spawn((
        OverlayText,
        Text2d::default(),
        TextFont {
            font_size: FontSize::Px(120.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.0, 0.0)),
        // Long messages such as "Level complete" wrap onto several centered lines.
        TextLayout::new(Justify::Center, LineBreak::WordBoundary),
        TextBounds {
            width: Some(WIDTH - 40.0),
            height: None,
        },
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, OVERLAY_DEPTH),
        Visibility::Hidden,
    ));
}

fn update_overlay(
    message: Res<OverlayMessage>,
    overlay: Single<(&mut Text2d, &mut Visibility), With<OverlayText>>,
) {
    if !message.is_changed() {
        return;
    }
    let (mut text, mut visibility) = overlay.into_inner();
    match &message.0 {
        Some(message) => {
            text.0.clone_from(message);
            *visibility = Visibility::Inherited;
        }
        None => *visibility = Visibility::Hidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_centered_red_message_on_top_and_hides_it_again() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(OverlayPlugin);
        app.update();
        let mut overlays = app.world_mut().query_filtered::<(
            &Text2d,
            &Visibility,
            &Transform,
            &Anchor,
            &TextColor,
        ), With<OverlayText>>();
        let (_, visibility, transform, anchor, color) = overlays.single(app.world()).unwrap();
        assert_eq!(*visibility, Visibility::Hidden);
        assert_eq!(transform.translation, Vec3::new(0.0, 0.0, OVERLAY_DEPTH));
        assert_eq!(*anchor, Anchor::CENTER);
        assert_eq!(color.0, Color::srgb(1.0, 0.0, 0.0));

        app.world_mut()
            .resource_mut::<OverlayMessage>()
            .show("Game Over");
        app.update();
        let (text, visibility, ..) = overlays.single(app.world()).unwrap();
        assert_eq!(text.0, "Game Over");
        assert_eq!(*visibility, Visibility::Inherited);

        app.world_mut().resource_mut::<OverlayMessage>().hide();
        app.update();
        let (_, visibility, ..) = overlays.single(app.world()).unwrap();
        assert_eq!(*visibility, Visibility::Hidden);
    }
}
