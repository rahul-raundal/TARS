//! Counts how many frames a second the graph shows while 5,000 dots move.
//!
//! `cargo run --release -p tars --example graph_speed`
//!
//! It uses a temporary folder and never touches real notes. The pointer is moved
//! inside the program, so nothing is clicked in other windows. Keep its window
//! visible: Windows draws hidden windows less often.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use gpui::{
    AnyWindowHandle, App, AsyncApp, Keystroke, PlatformInput, ScrollDelta, ScrollEvent, Window,
    point, px,
};
use gpui_kit_assets::AllAssets;
use tars_core::{Block, Mention, NoteSummary, PageLink, RichText, Style};
use tars_store::Store;
use tars_ui::Library;

const NOTES: usize = 5_000;
const LINKS_IN_A_NOTE: usize = 2;

fn main() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let store = Store::open(folder.path().to_owned())?;
    store.run_blocking(|database| {
        let notes: Vec<_> = (0..NOTES)
            .map(|index| {
                let mut note = NoteSummary::new(None);
                note.title = format!("Note {index}");
                note
            })
            .collect();
        let mut random = 7_usize;
        for (index, note) in notes.iter().enumerate() {
            let links: Vec<_> = (0..LINKS_IN_A_NOTE)
                .map(|_| {
                    random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    // Some notes get many links, as in real notes.
                    let below = (random >> 8) % (index + 1);
                    let to = &notes[below * below / NOTES];
                    let mention = Mention::Page {
                        link: PageLink::page(to.id),
                        title: to.title.as_str().into(),
                    };
                    Block::paragraph(RichText::mention(mention, &Style::default()))
                })
                .collect();
            database.save_note(note, &links)?;
        }
        Ok(())
    })?;
    let library = Library::load(store.clone())?;
    gpui_platform::application()
        .with_assets(AllAssets)
        .run(move |cx| {
            tars_ui::init(cx);
            let window = tars_ui::open_main_window(library, cx);
            cx.spawn(async move |cx| {
                let result = match window.await {
                    Ok(window) => measure(window.into(), cx).await,
                    Err(error) => Err(error),
                };
                if let Err(error) = result {
                    report(&format!("failed: {error:#}"));
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    store.finish()?;
    Ok(())
}

async fn measure(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<()> {
    wait(cx, 1.).await;
    press(window, "ctrl-g", cx)?;
    // Reading the notes and the first pictures.
    wait(cx, 1.).await;
    count(window, "whole graph", cx).await?;
    zoom(window, 600., cx)?;
    count(window, "zoomed in, with names", cx).await?;
    press(window, "ctrl-shift-g", cx)?;
    Ok(())
}

async fn wait(cx: &AsyncApp, seconds: f32) {
    let time = Duration::from_secs_f32(seconds);
    cx.background_executor().timer(time).await;
}

fn press(window: AnyWindowHandle, key: &'static str, cx: &mut AsyncApp) -> Result<()> {
    let key = Keystroke::parse(key).context("bad key")?;
    window.update(cx, |_, window, cx| window.dispatch_keystroke(key, cx))?;
    Ok(())
}

fn zoom(window: AnyWindowHandle, distance: f32, cx: &mut AsyncApp) -> Result<()> {
    window.update(cx, |_, window, cx| {
        let event = ScrollEvent {
            position: point(px(700.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(distance))),
            ..ScrollEvent::default()
        };
        // One turn of the wheel can only do so much.
        for _ in 0..3 {
            window.dispatch_event(PlatformInput::Scroll(event.clone()), cx);
        }
    })?;
    Ok(())
}

/// Notes the time of every frame for a while.
async fn count(window: AnyWindowHandle, name: &str, cx: &mut AsyncApp) -> Result<()> {
    type Times = Rc<RefCell<Vec<Instant>>>;
    fn next(times: Times, window: &Window, _: &mut App) {
        times.borrow_mut().push(Instant::now());
        let is_over = times.borrow()[0].elapsed() > Duration::from_secs(3);
        if !is_over {
            window.on_next_frame(move |window, cx| next(times, window, cx));
        }
    }
    let times = Times::default();
    window.update(cx, |_, window, cx| next(times.clone(), window, cx))?;
    wait(cx, 3.5).await;
    let times = times.borrow();
    let mut frames: Vec<_> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
    frames.sort_unstable();
    let total: Duration = frames.iter().sum();
    let at = |percent: usize| frames.get(frames.len().saturating_sub(1) * percent / 100);
    report(&format!(
        "{name}: {:.0} frames a second, middle {:.1?}, slowest 5% over {:.1?}",
        frames.len() as f32 / total.as_secs_f32(),
        at(50).copied().unwrap_or_default(),
        at(95).copied().unwrap_or_default(),
    ));
    Ok(())
}

#[expect(clippy::print_stdout, reason = "the result is for the terminal")]
fn report(line: &str) {
    println!("{line}");
}
