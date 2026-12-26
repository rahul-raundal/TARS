//! Measures the time from a key press to a finished frame in a long note.
//!
//! `cargo run --release -p tars --example typing_speed`
//!
//! It uses a temporary folder and never touches real notes. Keys are sent inside
//! the program, so nothing is typed into other windows. The time does not
//! include the graphics card showing the frame.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use gpui::{
    AsyncApp, Keystroke, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point, px,
};
use gpui_kit_assets::AllAssets;
use tars_core::{Block, Level, Mark, NoteSummary, RichText, Style, TextKind, plain_text};
use tars_store::Store;
use tars_ui::Library;

const BLOCKS: usize = 5_000;
const OTHER_NOTES: usize = 1_000;
const KEYS: usize = 300;

fn main() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let store = Store::open(folder.path().to_owned())?;
    store.run_blocking(|database| {
        for index in 0..OTHER_NOTES {
            let mut note = NoteSummary::new(None);
            note.title = format!("Note {index}");
            database.save_note(&note, &[Block::paragraph("text")])?;
        }
        let mut note = NoteSummary::new(None);
        note.title = "Long note".into();
        // Pinned notes come first, and the first note opens by itself.
        note.pinned = true;
        database.save_note(&note, &page())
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
    check(&store)
}

/// Fast times mean nothing if the keys went somewhere else.
fn check(store: &Store) -> Result<()> {
    let blocks = store.run_blocking(|database| {
        let notes = database.library()?.notes;
        let note = notes.iter().find(|note| note.title == "Long note");
        note.map_or(Ok(Vec::new()), |note| database.blocks(note.id))
    })?;
    let typed = plain_text(&blocks).matches('z').count();
    // The blocks added at the top were undone again.
    ensure!(
        blocks.len() == BLOCKS + KEYS && typed == KEYS * 2,
        "the note has {} blocks and {typed} typed letters",
        blocks.len()
    );
    report("the note holds exactly what was typed");
    Ok(())
}

fn page() -> Vec<Block> {
    let mut bold = Style::default();
    bold.marks.set(Mark::Bold, true);
    (0..BLOCKS)
        .map(|index| {
            let mut text = RichText::from("Some words, then ");
            text.push("bold ones", &bold);
            let rest = format!(
                " in block {index}. {}",
                "And more text. ".repeat(index % 12)
            );
            text.push(&rest, &Style::default());
            // Ends with a paragraph: Enter in an empty list item only ends the list.
            let place = (index + 4) % 6;
            let kind = match place {
                0 => TextKind::Heading(Level::Two),
                1 | 2 => TextKind::Number,
                3 => TextKind::ToDo { checked: false },
                4 => TextKind::Quote,
                _ => TextKind::Paragraph,
            };
            Block::text_block(kind, text).at_depth(usize::from(place == 2))
        })
        .collect()
}

async fn measure(window: gpui::AnyWindowHandle, cx: &mut AsyncApp) -> Result<()> {
    cx.background_executor().timer(Duration::from_secs(2)).await;
    let position = point(px(800.), px(400.));
    window.update(cx, |_, window, cx| {
        for event in [
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                click_count: 1,
                ..MouseDownEvent::default()
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                click_count: 1,
                ..MouseUpEvent::default()
            }),
        ] {
            window.dispatch_event(event, cx);
        }
    })?;
    time(window, "typing near the top", "z", cx).await?;
    press(window, "ctrl-end", cx)?;
    time(window, "typing at the end", "z", cx).await?;
    time(window, "Enter at the end", "enter", cx).await?;
    press(window, "ctrl-home", cx)?;
    time(window, "Enter at the top", "enter", cx).await?;
    time(window, "undo", "ctrl-z", cx).await?;
    // The first press selects one block, the second all of them.
    press(window, "ctrl-a", cx)?;
    let all = press(window, "ctrl-a", cx)?;
    let bold = press(window, "ctrl-b", cx)?;
    let undo = press(window, "ctrl-z", cx)?;
    report(&format!(
        "whole page: select {all:.1?}, bold {bold:.1?}, undo {undo:.1?}"
    ));
    Ok(())
}

/// Sends one key and draws the frame it causes.
fn press(window: gpui::AnyWindowHandle, key: &'static str, cx: &mut AsyncApp) -> Result<Duration> {
    let key = Keystroke::parse(key).context("bad key")?;
    let start = Instant::now();
    // The first update ends by running everything the edit set off.
    window.update(cx, |_, window, cx| window.dispatch_keystroke(key, cx))?;
    window.update(cx, |_, window, cx| window.draw(cx).clear(cx))?;
    Ok(start.elapsed())
}

async fn time(
    window: gpui::AnyWindowHandle,
    name: &str,
    key: &'static str,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut times = Vec::with_capacity(KEYS);
    for _ in 0..KEYS {
        times.push(press(window, key, cx)?);
        // Fast typing, which also lets automatic saves run in between.
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    times.sort_unstable();
    let at = |percent: usize| times[(times.len() - 1) * percent / 100];
    report(&format!(
        "{name}: middle {:.1?}, slowest 5% over {:.1?}, slowest {:.1?}",
        at(50),
        at(95),
        at(100)
    ));
    Ok(())
}

#[expect(clippy::print_stdout, reason = "the result is for the terminal")]
fn report(line: &str) {
    println!("{line}");
}
