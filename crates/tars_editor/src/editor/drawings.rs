//! Pictures and colours that take time to make: equations, diagrams and code.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui::{
    AppContext as _, Context, Hsla, Pixels, RenderImage, Rgba, SharedString, Size, Task, Window,
    px, size,
};
use tars_core::{BlockId, CodeView, TextKind};
use tars_media::{EquationStyle, Picture, Rgb, Token};

use super::Editor;

/// More equations than a page usually shows. Older ones are drawn again.
const MOST_EQUATIONS: usize = 300;
/// Longer code gets its colours a moment later, so typing stays quick.
const SHORT_CODE: usize = 8 * 1024;
/// A diagram is drawn again once typing stops for this long.
const DIAGRAM_DELAY: Duration = Duration::from_millis(250);

/// An equation, ready to draw. Sizes are those on the page.
#[derive(Debug)]
pub(crate) struct DrawnEquation {
    pub(crate) image: Arc<RenderImage>,
    pub(crate) size: Size<Pixels>,
    /// From the top to the line that letters stand on.
    pub(crate) baseline: Pixels,
}

pub(crate) type EquationResult = Result<Rc<DrawnEquation>, SharedString>;

#[derive(PartialEq, Eq, Hash)]
struct EquationKey {
    source: Arc<str>,
    is_block: bool,
    /// Sizes and colour, as they were asked for.
    look: [u32; 6],
}

type Colors = Rc<Vec<(Range<usize>, Token)>>;

struct ColoredCode {
    language: Arc<str>,
    code: Arc<str>,
    colors: Colors,
}

/// A picture and its size on the screen, or what is wrong with its source.
pub type DrawnPicture = Result<(Arc<RenderImage>, Size<Pixels>), SharedString>;

pub(super) struct Diagram {
    source: Arc<str>,
    is_dark: bool,
    scale: f32,
    /// The last one that was drawn, which stays until the next one is done.
    pub(super) shown: Option<DrawnPicture>,
    _task: Task<()>,
}

#[derive(Default)]
pub(super) struct Drawings {
    equations: RefCell<HashMap<EquationKey, EquationResult>>,
    code: RefCell<HashMap<BlockId, ColoredCode>>,
    pub(super) diagrams: HashMap<BlockId, Diagram>,
    /// Pictures that the graphics card can forget.
    unused: RefCell<Vec<Arc<RenderImage>>>,
}

/// A drawn picture in the form that the window shows.
pub fn to_image(picture: Picture) -> Option<Arc<RenderImage>> {
    let pixels = image::RgbaImage::from_raw(picture.width, picture.height, picture.pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

impl Drawings {
    /// Call once a frame.
    pub(super) fn drop_unused(&self, window: &mut Window) {
        for image in self.unused.take() {
            if let Err(error) = window.drop_image(image) {
                tracing::warn!("could not forget a picture: {error}");
            }
        }
    }

    pub(super) fn discard(&self, image: Arc<RenderImage>) {
        self.unused.borrow_mut().push(image);
    }

    /// Call when another page is shown.
    pub(super) fn clear(&mut self) {
        self.code.get_mut().clear();
        for (_, diagram) in self.diagrams.drain() {
            if let Some(Ok((image, _))) = diagram.shown {
                self.unused.get_mut().push(image);
            }
        }
        self.clear_equations();
    }

    fn clear_equations(&self) {
        for (_, equation) in self.equations.borrow_mut().drain() {
            if let Ok(equation) = equation {
                self.discard(equation.image.clone());
            }
        }
    }

    /// Forgets blocks that are gone.
    pub(super) fn keep(&mut self, blocks: &HashSet<BlockId>) {
        self.code.get_mut().retain(|id, _| blocks.contains(id));
        let unused = self.unused.get_mut();
        self.diagrams.retain(|id, diagram| {
            let is_kept = blocks.contains(id);
            if !is_kept && let Some(Ok((image, _))) = &diagram.shown {
                unused.push(image.clone());
            }
            is_kept
        });
    }

    pub(super) fn has_blocks(&self) -> bool {
        !self.diagrams.is_empty()
    }

    pub(super) fn equation(
        &self,
        source: &Arc<str>,
        is_block: bool,
        text_size: Pixels,
        color: Hsla,
        window: &Window,
    ) -> EquationResult {
        let scale = window.scale_factor();
        let Rgba { r, g, b, .. } = color.to_rgb();
        // Hundredths are more than anyone can see.
        let look = [
            f32::from(text_size),
            scale,
            r * 255.,
            g * 255.,
            b * 255.,
            0.,
        ]
        .map(|part| (part * 100.).round() as u32);
        let key = EquationKey {
            source: source.clone(),
            is_block,
            look,
        };
        if let Some(done) = self.equations.borrow().get(&key) {
            return done.clone();
        }
        let style = EquationStyle {
            size: f32::from(text_size) * if is_block { 1.21 } else { 1.1 },
            scale,
            color: Rgb((r * 255.) as u8, (g * 255.) as u8, (b * 255.) as u8),
            is_block,
        };
        let drawn = tars_media::equation(source, style)
            .map_err(|error| SharedString::from(error.to_string()))
            .and_then(|equation| {
                Ok(Rc::new(DrawnEquation {
                    size: size(px(equation.width), px(equation.height)),
                    baseline: px(equation.baseline),
                    image: to_image(equation.picture)
                        .ok_or_else(|| SharedString::from("This equation is empty"))?,
                }))
            });
        if self.equations.borrow().len() >= MOST_EQUATIONS {
            self.clear_equations();
        }
        self.equations.borrow_mut().insert(key, drawn.clone());
        drawn
    }
}

/// Draws an equation while the user writes it. The error says what is wrong
/// with it.
pub fn equation_preview(
    source: &str,
    text_size: Pixels,
    color: Hsla,
    window: &Window,
) -> DrawnPicture {
    let drawn = Drawings::default().equation(&source.into(), true, text_size, color, window)?;
    Ok((drawn.image.clone(), drawn.size))
}

impl Editor {
    /// The colours of the parts of some code. They may come a moment later.
    pub(super) fn code_colors(&self, block: usize) -> Colors {
        let blocks = self.document.blocks();
        let (Some(TextKind::Code { language, .. }), Some(text)) =
            (blocks[block].text_kind(), blocks[block].text())
        else {
            return Colors::default();
        };
        let id = blocks[block].id;
        if let Some(done) = self.drawings.code.borrow().get(&id)
            && done.language == *language
            && done.code.as_ref() == text.as_str()
        {
            return done.colors.clone();
        }
        if language.is_empty() || text.len() > SHORT_CODE {
            return Colors::default();
        }
        let colors = Colors::new(tars_media::highlight(language, text.as_str()));
        self.drawings.code.borrow_mut().insert(
            id,
            ColoredCode {
                language: language.clone(),
                code: text.as_str().into(),
                colors: colors.clone(),
            },
        );
        colors
    }

    /// Starts work that a row will need to be drawn. Call before drawing it.
    pub(super) fn prepare_drawing(&mut self, row: usize, window: &Window, cx: &mut Context<Self>) {
        let block = self.block_of(row);
        let (Some(TextKind::Code { language, view, .. }), Some(text)) =
            (block.text_kind(), block.text())
        else {
            return;
        };
        let (id, view, language) = (block.id, *view, language.clone());
        let source: Arc<str> = text.as_str().into();
        if language.as_ref() != "mermaid" {
            if source.len() > SHORT_CODE && !language.is_empty() {
                self.color_later(id, language, source, cx);
            }
            return;
        }
        if view == CodeView::Code {
            return;
        }
        let (is_dark, scale) = (self.style.is_dark, window.scale_factor());
        let old = self.drawings.diagrams.get(&id);
        if old.is_some_and(|old| {
            old.source == source && old.is_dark == is_dark && old.scale.to_bits() == scale.to_bits()
        }) {
            return;
        }
        let delay = old.map(|_| DIAGRAM_DELAY);
        let task = cx.spawn({
            let source = source.clone();
            async move |this, cx| {
                if let Some(delay) = delay {
                    cx.background_executor().timer(delay).await;
                }
                let drawn = cx
                    .background_spawn(async move { tars_media::diagram(&source, is_dark, scale) })
                    .await;
                let drawn = drawn
                    .map_err(|error| SharedString::from(error.to_string()))
                    .and_then(|picture| {
                        let size = size(
                            px(picture.width as f32 / scale),
                            px(picture.height as f32 / scale),
                        );
                        let image = to_image(picture)
                            .ok_or_else(|| SharedString::from("This diagram is empty"))?;
                        Ok((image, size))
                    });
                // An error here only means the editor is gone.
                this.update(cx, |this, cx| {
                    let Some(diagram) = this.drawings.diagrams.get_mut(&id) else {
                        return;
                    };
                    if let Some(Ok((old, _))) = diagram.shown.replace(drawn) {
                        this.drawings.discard(old);
                    }
                    cx.notify();
                })
                .ok();
            }
        });
        let shown = self
            .drawings
            .diagrams
            .remove(&id)
            .and_then(|diagram| diagram.shown);
        self.drawings.diagrams.insert(
            id,
            Diagram {
                source,
                is_dark,
                scale,
                shown,
                _task: task,
            },
        );
    }

    fn color_later(&self, id: BlockId, language: Arc<str>, code: Arc<str>, cx: &mut Context<Self>) {
        let is_started = self
            .drawings
            .code
            .borrow()
            .get(&id)
            .is_some_and(|done| done.language == language && done.code == code);
        if is_started {
            return;
        }
        // Remembered at once, so the next frame doesn't start this again.
        self.drawings.code.borrow_mut().insert(
            id,
            ColoredCode {
                language: language.clone(),
                code: code.clone(),
                colors: Colors::default(),
            },
        );
        cx.spawn(async move |this, cx| {
            let work = (language.clone(), code.clone());
            let colors = cx
                .background_spawn(async move { tars_media::highlight(&work.0, &work.1) })
                .await;
            // An error here only means the editor is gone.
            this.update(cx, |this, cx| {
                if let Some(waiting) = this.drawings.code.get_mut().get_mut(&id)
                    && waiting.language == language
                    && waiting.code == code
                {
                    waiting.colors = Rc::new(colors);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
