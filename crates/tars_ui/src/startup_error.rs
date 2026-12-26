use anyhow::Result;
use gpui::{
    App, Bounds, Context, SharedString, Task, Window, WindowBounds, WindowHandle, WindowOptions,
    div, prelude::*, px, size,
};
use gpui_base::Root;
use gpui_component::{ActiveTheme as _, TitleBar, v_flex};

/// Shown instead of the main window when the notes can't be opened.
struct StartupError(SharedString);

impl Render for StartupError {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(TitleBar::new().child("Tars"))
            .child(
                v_flex()
                    .flex_1()
                    .justify_center()
                    .gap_2()
                    .p_6()
                    .child(div().text_xl().child("Tars could not open your notes"))
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(self.0.clone()),
                    ),
            )
    }
}

/// Opens a window that says why Tars could not start.
pub fn open_startup_error(
    message: impl Into<SharedString>,
    cx: &mut App,
) -> Task<Result<WindowHandle<Root>>> {
    let message = message.into();
    let bounds = Bounds::centered(None, size(px(520.), px(260.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..TitleBar::window_options()
    };
    cx.open_window(options, |window, cx| {
        window.set_window_title("Tars");
        let view = cx.new(|_| StartupError(message));
        cx.new(|cx| Root::new(view, window, cx))
    })
}
