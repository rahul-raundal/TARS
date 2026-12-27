//! Icons of pages, and small copies of pictures.

use std::{path::Path, sync::Arc};

use gpui::{
    AnyElement, App, Asset, Entity, Hsla, RenderImage, SharedString, Window, prelude::*, rems, svg,
};
use gpui_component::ActiveTheme as _;
use tars_core::{FileHash, PageIcon};
use tars_editor::{render_page_icon, to_image};
use tars_media::Scene;

use crate::{
    library::{Library, backdrop_path},
    settings::BackdropChoice,
    theme,
};

/// The icon of a page. `size` is in rems.
pub(crate) fn page_icon(
    icon: Option<&PageIcon>,
    size: f32,
    color: Hsla,
    library: &Library,
    cx: &App,
) -> AnyElement {
    render_page_icon(
        icon,
        cx.theme().font_size * size,
        color,
        |tint| theme::tint(tint, cx),
        |file| Some(library.file_path(file)),
    )
}

/// One of the icons that come with Tars, by its name.
pub(crate) fn symbol(name: &str, size: f32, color: Hsla) -> impl IntoElement + use<> {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .flex_none()
        .size(rems(size))
        .text_color(color)
}

/// Pixels of a small copy. Enough for a card on a sharp screen.
const THUMBNAIL_SIZE: u32 = 256;

/// Pixels of a small copy of a background.
const SCENE_WIDTH: u32 = 240;

/// Reads a small, square copy of a picture on another thread.
enum Thumbnail {}

impl Asset for Thumbnail {
    type Source = Arc<Path>;
    type Output = Option<Arc<RenderImage>>;

    fn load(path: Arc<Path>, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        make_thumbnail(path)
    }
}

async fn make_thumbnail(path: Arc<Path>) -> Option<Arc<RenderImage>> {
    match tars_media::thumbnail(&path, THUMBNAIL_SIZE) {
        Ok(picture) => to_image(picture),
        Err(error) => {
            tracing::warn!("could not make a small picture: {error}");
            None
        }
    }
}

/// Draws a small copy of one of the backgrounds that come with Tars.
enum SceneThumbnail {}

impl Asset for SceneThumbnail {
    type Source = Scene;
    type Output = Option<Arc<RenderImage>>;

    fn load(scene: Scene, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        draw_scene(scene)
    }
}

async fn draw_scene(scene: Scene) -> Option<Arc<RenderImage>> {
    to_image(tars_media::scene_thumbnail(scene, SCENE_WIDTH))
}

pub(crate) enum SmallPicture {
    Loading,
    Ready(Arc<RenderImage>),
    /// The file is missing, or not a picture that Tars can read.
    Failed,
}

/// A small copy of a stored picture.
pub(crate) fn thumbnail(
    file: &FileHash,
    library: &Entity<Library>,
    window: &mut Window,
    cx: &mut App,
) -> SmallPicture {
    let path: Arc<Path> = library.read(cx).file_path(file).into();
    small(window.use_asset::<Thumbnail>(&path, cx))
}

/// A small copy of a picture for behind the glass.
pub(crate) fn backdrop_thumbnail(
    choice: &BackdropChoice,
    library: &Entity<Library>,
    window: &mut Window,
    cx: &mut App,
) -> SmallPicture {
    let scene = match choice {
        BackdropChoice::Own(name) => {
            return match backdrop_path(&library.read(cx).data_folder(), name) {
                Some(path) => small(window.use_asset::<Thumbnail>(&path.into(), cx)),
                None => SmallPicture::Failed,
            };
        }
        BackdropChoice::Clouds => Scene::Clouds,
        BackdropChoice::Aurora => Scene::Aurora,
        BackdropChoice::Hills => Scene::Hills,
        BackdropChoice::Silk => Scene::Silk,
    };
    small(window.use_asset::<SceneThumbnail>(&scene, cx))
}

fn small(loaded: Option<Option<Arc<RenderImage>>>) -> SmallPicture {
    match loaded {
        None => SmallPicture::Loading,
        Some(Some(image)) => SmallPicture::Ready(image),
        Some(None) => SmallPicture::Failed,
    }
}
