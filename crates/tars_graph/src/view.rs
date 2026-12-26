//! The part of the window that shows a graph.

use std::{sync::Arc, time::Duration};

use gpui::{
    App, Bounds, ContentMask, Context, CursorStyle, EventEmitter, FocusHandle, Focusable,
    KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollEvent, ShapedLine, Task, Window, actions, canvas, div, prelude::*, px,
};

use crate::{
    camera::Camera,
    data::{Graph, NodeKey},
    layout::{Forces, Input, Simulation, Vec2, place},
    paint::GraphStyle,
    settings::GraphSettings,
};

const CONTEXT: &str = "Graph";
/// How far the pointer moves before a press becomes a drag.
const DRAG_DISTANCE: f32 = 4.;
/// Dots can be hit this far outside their edge, because most are small.
const EASY_TO_HIT: f32 = 4.;
const KEY_ZOOM: f32 = 1.25;
const KEY_PAN: f32 = 40.;
const KEY_PAN_FAST: f32 = 200.;
/// Warm enough for a changed graph to find a new shape without jumping.
const LUKEWARM: f32 = 0.3;
const LAPSE_TICK: Duration = Duration::from_millis(33);
const LAPSE_SECONDS: std::ops::RangeInclusive<f32> = 3.0..=20.;

actions!(
    graph,
    [
        ZoomIn,
        ZoomOut,
        PanLeft,
        PanRight,
        PanUp,
        PanDown,
        PanLeftFast,
        PanRightFast,
        PanUpFast,
        PanDownFast
    ]
);

pub(crate) fn bind_keys(cx: &mut App) {
    let graph = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("=", ZoomIn, graph),
        KeyBinding::new("+", ZoomIn, graph),
        KeyBinding::new("shift-+", ZoomIn, graph),
        KeyBinding::new("-", ZoomOut, graph),
        KeyBinding::new("left", PanLeft, graph),
        KeyBinding::new("right", PanRight, graph),
        KeyBinding::new("up", PanUp, graph),
        KeyBinding::new("down", PanDown, graph),
        KeyBinding::new("shift-left", PanLeftFast, graph),
        KeyBinding::new("shift-right", PanRightFast, graph),
        KeyBinding::new("shift-up", PanUpFast, graph),
        KeyBinding::new("shift-down", PanDownFast, graph),
    ]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphEvent {
    Clicked(NodeKey),
    /// The time-lapse started or ended.
    LapseChanged,
}

/// Settings that change how the graph is drawn, but not where the dots are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Display {
    pub arrows: bool,
    pub text_fade: f32,
    pub dot_size: f32,
    pub line_width: f32,
}

impl From<&GraphSettings> for Display {
    fn from(settings: &GraphSettings) -> Self {
        Self {
            arrows: settings.arrows,
            text_fade: settings.text_fade.clamp(-10., 10.),
            dot_size: settings.dot_size.clamp(0.1, 10.),
            line_width: settings.line_width.clamp(0.1, 10.),
        }
    }
}

/// The mouse button is held down.
enum Press {
    /// Not moved far enough yet to mean a drag.
    Waiting {
        node: Option<usize>,
        start: Point<Pixels>,
    },
    Pan {
        last: Point<Pixels>,
    },
    Node {
        node: usize,
        at: Vec2,
    },
}

/// Moving the dots takes too long for the window's thread in a large graph. The
/// simulation goes to another thread for each step and comes back with it.
enum Engine {
    Here(Box<Simulation>),
    /// Dropping the task forgets the step.
    Away(#[expect(dead_code, reason = "keeps the step running")] Task<()>),
}

/// Dots appear one after another, oldest first.
struct Lapse {
    shown: f32,
    _tick: Task<()>,
}

/// Pages and their links as dots and lines.
pub struct GraphView {
    focus: FocusHandle,
    pub(crate) style: GraphStyle,
    pub(crate) display: Display,
    forces: Forces,
    pub(crate) graph: Arc<Graph>,
    /// Where each dot was after the last finished step.
    pub(crate) positions: Vec<Vec2>,
    engine: Engine,
    /// How warm the simulation has to be at its next step.
    heat: f32,
    waits_for_frame: bool,
    pub(crate) camera: Camera,
    /// Keeps the whole graph in view until the user moves it.
    follows: bool,
    bounds: Bounds<Pixels>,
    hovered: Option<usize>,
    press: Option<Press>,
    lapse: Option<Lapse>,
    /// The names of dots, once they have been drawn at `name_size`.
    pub(crate) names: Vec<Option<ShapedLine>>,
    pub(crate) name_size: Pixels,
    /// Every dot, starting with the most incoming links.
    pub(crate) by_size: Vec<u32>,
}

impl EventEmitter<GraphEvent> for GraphView {}

impl GraphView {
    pub fn new(style: GraphStyle, settings: &GraphSettings, cx: &mut Context<Self>) -> Self {
        let graph = Graph::default();
        Self {
            focus: cx.focus_handle(),
            style,
            display: settings.into(),
            forces: settings.into(),
            engine: Engine::Here(Box::new(Simulation::new(&graph, Vec::new(), 0.))),
            graph: Arc::new(graph),
            positions: Vec::new(),
            heat: 0.,
            waits_for_frame: false,
            camera: Camera::default(),
            follows: true,
            bounds: Bounds::default(),
            hovered: None,
            press: None,
            lapse: None,
            names: Vec::new(),
            name_size: Pixels::ZERO,
            by_size: Vec::new(),
        }
    }

    pub const fn graph(&self) -> &Arc<Graph> {
        &self.graph
    }

    pub fn set_style(&mut self, style: GraphStyle, cx: &mut Context<Self>) {
        if self.style != style {
            self.style = style;
            // Another font may have come with it.
            self.names.fill(None);
            cx.notify();
        }
    }

    /// Uses changed display and force settings at once.
    pub fn set_settings(&mut self, settings: &GraphSettings, cx: &mut Context<Self>) {
        self.display = settings.into();
        let forces = settings.into();
        if self.forces != forces {
            self.forces = forces;
            self.heat = LUKEWARM;
        }
        cx.notify();
    }

    /// Shows a new or changed graph. Dots that were there stay where they are.
    pub fn show(&mut self, graph: Graph, cx: &mut Context<Self>) {
        if *self.graph == graph {
            return;
        }
        self.names = vec![None; graph.nodes.len()];
        let mut by_size: Vec<_> = (0_u32..).take(graph.nodes.len()).collect();
        by_size.sort_by_key(|node| std::cmp::Reverse(graph.nodes[*node as usize].incoming));
        self.by_size = by_size;
        if self.graph.has_same_shape(&graph) {
            self.graph = Arc::new(graph);
            cx.notify();
            return;
        }

        let old = std::mem::replace(&mut self.graph, Arc::new(graph));
        let known: std::collections::HashMap<_, _> = old
            .nodes
            .iter()
            .map(|node| &node.key)
            .zip(self.positions.iter().copied())
            .collect();
        self.positions = place(&self.graph, |key| known.get(key).copied());
        let is_new = !self
            .graph
            .nodes
            .iter()
            .any(|node| known.contains_key(&node.key));
        let heat = if is_new { 1. } else { LUKEWARM };
        self.follows |= is_new;
        let simulation = Simulation::new(&self.graph, self.positions.clone(), heat);
        self.engine = Engine::Here(Box::new(simulation));
        self.heat = heat;
        // They are numbers of dots in the old graph.
        self.press = None;
        self.hovered = None;
        cx.notify();
    }

    /// How many dots there are now. It is less than all during a time-lapse.
    pub(crate) fn shown(&self) -> usize {
        let all = self.positions.len();
        match &self.lapse {
            // The number is small and positive.
            Some(lapse) => (lapse.shown as usize).clamp(1.min(all), all),
            None => all,
        }
    }

    fn is_busy(&self) -> bool {
        self.lapse.is_some() || matches!(self.press, Some(Press::Node { .. }))
    }

    /// Asks for a call at the next frame if anything moves. Drawing does this, so a
    /// graph that isn't shown costs nothing.
    fn keep_moving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_still = matches!(&self.engine, Engine::Here(simulation) if simulation.is_still());
        if self.waits_for_frame || is_still && self.heat == 0. && !self.is_busy() {
            return;
        }
        self.waits_for_frame = true;
        cx.on_next_frame(window, Self::next_frame);
    }

    /// Shows the last step and starts the next one, which has until the next
    /// frame to finish.
    fn next_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.waits_for_frame = false;
        let idle = Engine::Away(Task::ready(()));
        let mut simulation = match std::mem::replace(&mut self.engine, idle) {
            Engine::Here(simulation) => simulation,
            away @ Engine::Away(_) => {
                self.engine = away;
                return self.keep_moving(window, cx);
            }
        };
        self.positions.clear();
        self.positions.extend_from_slice(simulation.positions());
        let held = match self.press {
            Some(Press::Node { node, at }) => {
                // The pointer has moved on since the step began.
                self.positions[node] = at;
                Some((node, at))
            }
            Some(Press::Waiting { .. } | Press::Pan { .. }) | None => None,
        };
        cx.notify();
        simulation.warm_up(std::mem::take(&mut self.heat));
        if simulation.is_still() && !self.is_busy() {
            self.engine = Engine::Here(simulation);
            return;
        }
        let input = Input {
            forces: self.forces,
            shown: self.shown(),
            held,
            busy: self.is_busy(),
        };
        let step = cx.background_spawn(async move {
            simulation.step(&input);
            simulation
        });
        self.engine = Engine::Away(cx.spawn(async move |this, cx| {
            let simulation = step.await;
            // An error here only means the window is closing.
            this.update(cx, |this, _| this.engine = Engine::Here(simulation))
                .ok();
        }));
    }

    // Time-lapse

    pub const fn is_playing(&self) -> bool {
        self.lapse.is_some()
    }

    /// Starts the time-lapse, or ends it and shows every dot again.
    pub fn toggle_lapse(&mut self, cx: &mut Context<Self>) {
        if self.lapse.take().is_none() && !self.graph.nodes.is_empty() {
            self.follows = true;
            self.hovered = None;
            self.lapse = Some(Lapse {
                shown: 1.,
                _tick: cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(LAPSE_TICK).await;
                        // An error here only means the window is closing.
                        if !this.update(cx, Self::advance_lapse).unwrap_or(false) {
                            break;
                        }
                    }
                }),
            });
        }
        self.heat = LUKEWARM;
        cx.emit(GraphEvent::LapseChanged);
        cx.notify();
    }

    /// Returns whether there is more to come.
    fn advance_lapse(&mut self, cx: &mut Context<Self>) -> bool {
        let count = self.graph.nodes.len() as f32;
        let Some(lapse) = &mut self.lapse else {
            return false;
        };
        let seconds = (count * 0.15).clamp(*LAPSE_SECONDS.start(), *LAPSE_SECONDS.end());
        lapse.shown += count / seconds * LAPSE_TICK.as_secs_f32();
        let goes_on = lapse.shown < count;
        if !goes_on {
            self.lapse = None;
            self.heat = LUKEWARM;
            cx.emit(GraphEvent::LapseChanged);
        }
        cx.notify();
        goes_on
    }

    // Moving around

    fn size(&self) -> Vec2 {
        [
            self.bounds.size.width.into(),
            self.bounds.size.height.into(),
        ]
    }

    fn in_view(&self, at: Point<Pixels>) -> Vec2 {
        let at = at - self.bounds.origin;
        [at.x.into(), at.y.into()]
    }

    /// Shows the whole graph, and keeps it in view while it moves.
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.follows = true;
        cx.notify();
    }

    fn zoom(&mut self, at: Vec2, by: f32, cx: &mut Context<Self>) {
        self.follows = false;
        self.camera.zoom_at(at, self.size(), by);
        cx.notify();
    }

    fn zoom_middle(&mut self, by: f32, cx: &mut Context<Self>) {
        let middle = self.size().map(|side| side / 2.);
        self.zoom(middle, by, cx);
    }

    fn pan(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.follows = false;
        self.camera.pan([x, y]);
        cx.notify();
    }

    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let distance = f32::from(event.delta.pixel_delta(px(20.)).y).clamp(-200., 200.);
        // One notch of a wheel is three lines, which zooms by a fifth.
        self.zoom(self.in_view(event.position), (distance * 0.003).exp(), cx);
        cx.stop_propagation();
    }

    // Pointer

    /// The dot at a place in the window.
    fn node_at(&self, at: Point<Pixels>) -> Option<usize> {
        let ([x, y], size) = (self.in_view(at), self.size());
        self.positions[..self.shown()]
            .iter()
            .enumerate()
            .map(|(node, place)| {
                let [node_x, node_y] = self.camera.to_view(*place, size);
                let outside = (node_x - x).hypot(node_y - y) - self.radius(node);
                (node, outside)
            })
            .filter(|(_, outside)| *outside <= EASY_TO_HIT)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(node, _)| node)
    }

    /// What the dot at a place in the window stands for.
    pub fn key_at(&self, at: Point<Pixels>) -> Option<&NodeKey> {
        Some(&self.graph.nodes[self.node_at(at)?].key)
    }

    /// The dot to highlight.
    pub(crate) fn pointed(&self) -> Option<usize> {
        let pointed = match self.press {
            Some(Press::Node { node, .. }) => Some(node),
            Some(Press::Pan { .. }) => None,
            Some(Press::Waiting { node, .. }) => node,
            None => self.hovered,
        };
        pointed.filter(|node| *node < self.shown())
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let hovered = self.node_at(event.position);
        if self.press.is_none() && self.hovered != hovered {
            self.hovered = hovered;
            cx.notify();
        }
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.press = Some(Press::Waiting {
            node: self.node_at(event.position),
            start: event.position,
        });
        cx.notify();
    }

    /// The pointer moved, inside the graph or not, with the button held.
    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // It was let go outside the window.
            return self.released(event.position, cx);
        }
        let at = self
            .camera
            .to_graph(self.in_view(event.position), self.size());
        match &mut self.press {
            Some(Press::Waiting { node, start }) => {
                let moved = event.position - *start;
                if f32::from(moved.x).hypot(moved.y.into()) < DRAG_DISTANCE {
                    return;
                }
                self.follows = false;
                self.press = Some(match *node {
                    Some(node) => Press::Node { node, at },
                    None => Press::Pan { last: *start },
                });
                self.dragged(event, cx);
            }
            Some(Press::Pan { last }) => {
                let by = event.position - std::mem::replace(last, event.position);
                self.pan(by.x.into(), by.y.into(), cx);
            }
            Some(Press::Node { node, at: held }) => {
                *held = at;
                if let Some(place) = self.positions.get_mut(*node) {
                    *place = at;
                }
                cx.notify();
            }
            None => {}
        }
    }

    fn released(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let press = self.press.take();
        self.hovered = self.node_at(at);
        if let Some(Press::Waiting {
            node: Some(node), ..
        }) = press
            && let Some(node) = self.graph.nodes.get(node)
        {
            cx.emit(GraphEvent::Clicked(node.key.clone()));
        }
        cx.notify();
    }

    /// While the button is held, the pointer counts everywhere in the window.
    fn listen_to_drag(&self, window: &mut Window, cx: &Context<Self>) {
        if self.press.is_none() {
            return;
        }
        let this = cx.weak_entity();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase.capture() {
                // An error here only means the window is closing.
                this.update(cx, |this, cx| this.dragged(event, cx)).ok();
            }
        });
        let this = cx.weak_entity();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                this.update(cx, |this, cx| this.released(event.position, cx))
                    .ok();
            }
        });
    }
}

impl Focusable for GraphView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for GraphView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_moving(window, cx);
        let this = cx.entity();
        let graph = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                this.update(cx, |this, cx| {
                    this.bounds = bounds;
                    if this.follows {
                        let shown = this.shown();
                        let size = this.size();
                        this.camera.fit(&this.positions[..shown], size);
                    }
                    this.listen_to_drag(window, cx);
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        this.paint(bounds, window, cx);
                    });
                });
            },
        );
        let cursor = match (&self.press, self.pointed()) {
            (Some(Press::Pan { .. } | Press::Node { .. }), _) => CursorStyle::ClosedHand,
            (Some(Press::Waiting { .. }) | None, Some(_)) => CursorStyle::PointingHand,
            (Some(Press::Waiting { .. }) | None, None) => CursorStyle::Arrow,
        };
        div()
            .id("graph")
            .size_full()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(cursor)
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom_middle(KEY_ZOOM, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                this.zoom_middle(1. / KEY_ZOOM, cx);
            }))
            // The keys move the view, so the graph goes the other way.
            .on_action(cx.listener(|this, _: &PanLeft, _, cx| this.pan(KEY_PAN, 0., cx)))
            .on_action(cx.listener(|this, _: &PanRight, _, cx| this.pan(-KEY_PAN, 0., cx)))
            .on_action(cx.listener(|this, _: &PanUp, _, cx| this.pan(0., KEY_PAN, cx)))
            .on_action(cx.listener(|this, _: &PanDown, _, cx| this.pan(0., -KEY_PAN, cx)))
            .on_action(cx.listener(|this, _: &PanLeftFast, _, cx| {
                this.pan(KEY_PAN_FAST, 0., cx);
            }))
            .on_action(cx.listener(|this, _: &PanRightFast, _, cx| {
                this.pan(-KEY_PAN_FAST, 0., cx);
            }))
            .on_action(cx.listener(|this, _: &PanUpFast, _, cx| {
                this.pan(0., KEY_PAN_FAST, cx);
            }))
            .on_action(cx.listener(|this, _: &PanDownFast, _, cx| {
                this.pan(0., -KEY_PAN_FAST, cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_move(cx.listener(Self::pointer_moved))
            .on_scroll(cx.listener(Self::scrolled))
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
                if !is_over && this.hovered.take().is_some() {
                    cx.notify();
                }
            }))
            .child(graph.size_full())
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};
    use jiff::Timestamp;
    use tars_core::PageId;

    use super::*;
    use crate::data::{GraphPage, GraphSource, GraphTarget};

    fn style() -> GraphStyle {
        let color = gpui::black();
        GraphStyle {
            background: gpui::white(),
            line: color,
            highlight: color,
            page: color,
            tag: color,
            missing: color,
            file: color,
            text: color,
            tints: [color; 9],
        }
    }

    /// The first page links to all the others.
    fn star(count: usize) -> Graph {
        let mut pages: Vec<_> = (0..count)
            .map(|index| GraphPage {
                page: PageId::new(),
                title: format!("Page {index}").into(),
                created: Timestamp::from_second(i64::try_from(index).unwrap()).unwrap(),
                tags: Vec::new(),
                files: Vec::new(),
                links: Vec::new(),
                hidden: false,
            })
            .collect();
        let links = pages[1..].iter().map(|page| GraphTarget::Page(page.page));
        pages[0].links = links.collect();
        let source = GraphSource {
            pages,
            ..GraphSource::default()
        };
        Graph::new(&source, &GraphSettings::default())
    }

    struct Harness {
        view: Entity<GraphView>,
        clicked: std::rc::Rc<std::cell::RefCell<Vec<NodeKey>>>,
        cx: VisualTestContext,
    }

    impl Harness {
        fn new(graph: Graph, cx: &mut TestAppContext) -> Self {
            cx.update(crate::init);
            let window = cx.add_window(|window, cx| {
                let mut view = GraphView::new(style(), &GraphSettings::default(), cx);
                view.show(graph, cx);
                window.focus(&view.focus, cx);
                view
            });
            let view = window.root(cx).unwrap();
            let clicked = std::rc::Rc::<std::cell::RefCell<Vec<_>>>::default();
            let seen = clicked.clone();
            cx.update(|cx| {
                cx.subscribe(&view, move |_, event, _| {
                    if let GraphEvent::Clicked(key) = event {
                        seen.borrow_mut().push(key.clone());
                    }
                })
                .detach();
            });
            let mut harness = Self {
                view,
                clicked,
                cx: VisualTestContext::from_window(window.into(), cx),
            };
            harness.settle();
            harness
        }

        /// Goes on for one frame. Returns whether anything still moves.
        fn frame(&mut self) -> bool {
            self.cx.run_until_parked();
            let waiting = self.cx.update(|window, cx| window.simulate_next_frame(cx));
            self.cx.run_until_parked();
            waiting > 0
        }

        fn settle(&mut self) {
            let frames = (0..1_000).take_while(|_| self.frame()).count();
            assert!(frames < 1_000, "it never comes to rest");
        }

        fn read<R>(&self, read: impl FnOnce(&GraphView) -> R) -> R {
            self.view.read_with(&self.cx, |view, _| read(view))
        }

        fn place(&self, node: usize) -> Point<Pixels> {
            self.read(|view| {
                let [x, y] = view.camera.to_view(view.positions[node], view.size());
                view.bounds.origin + point(px(x), px(y))
            })
        }
    }

    #[gpui::test]
    fn the_whole_graph_is_in_view_until_the_user_moves_it(cx: &mut TestAppContext) {
        let mut window = Harness::new(star(12), cx);
        window.read(|view| {
            assert_eq!(view.positions.len(), 12);
            let size = view.size();
            for at in &view.positions {
                let [x, y] = view.camera.to_view(*at, size);
                assert!((0.0..size[0]).contains(&x) && (0.0..size[1]).contains(&y));
            }
        });
        let zoom = window.read(|view| view.camera.zoom);
        let before = window.place(0);
        window.cx.simulate_keystrokes("- left");
        assert!(window.read(|view| view.camera.zoom) < zoom);
        assert!(window.place(0).x > before.x);
        let slow = window.place(0).x;
        window.cx.simulate_keystrokes("shift-left");
        assert!(window.place(0).x > slow + px(100.));
        window.view.update(&mut window.cx, |view, cx| view.fit(cx));
        window.settle();
        assert_eq!(window.read(|view| view.camera.zoom), zoom);
    }

    #[gpui::test]
    fn a_click_opens_and_a_drag_moves(cx: &mut TestAppContext) {
        let mut window = Harness::new(star(4), cx);
        let none = Modifiers::none();
        let key = window.read(|view| view.graph.nodes[2].key.clone());
        let at = window.place(2);
        window.cx.simulate_mouse_move(at, None, none);
        assert_eq!(window.read(GraphView::pointed), Some(2));
        assert_eq!(
            window.read(|view| view.key_at(at).cloned()),
            Some(key.clone())
        );
        window.cx.simulate_click(at, none);
        assert_eq!(*window.clicked.borrow(), [key]);

        let (before, left) = (window.read(|view| view.positions[2]), MouseButton::Left);
        window.cx.simulate_mouse_down(at, left, none);
        let to = at + point(px(60.), px(30.));
        window.cx.simulate_mouse_move(to, left, none);
        for _ in 0..5 {
            assert!(window.frame());
        }
        let moved = window.place(2) - to;
        assert!(moved.x.abs() < px(1.) && moved.y.abs() < px(1.));
        window.cx.simulate_mouse_up(to, left, none);
        assert_ne!(window.read(|view| view.positions[2]), before);
        assert_eq!(window.clicked.borrow().len(), 1);
        // It joins the others again and everything comes to rest.
        window.settle();
        assert!(window.read(|view| !view.is_busy()));
    }

    #[gpui::test]
    fn dragging_empty_space_moves_everything(cx: &mut TestAppContext) {
        let mut window = Harness::new(star(3), cx);
        let (before, zoom) = (window.place(1), window.read(|view| view.camera.zoom));
        let (corner, left) = (point(px(3.), px(3.)), MouseButton::Left);
        let none = Modifiers::none();
        window.cx.simulate_mouse_down(corner, left, none);
        let to = corner + point(px(50.), px(20.));
        window.cx.simulate_mouse_move(to, left, none);
        window.cx.simulate_mouse_up(to, left, none);
        let moved = window.place(1) - before;
        assert!((moved.x - px(50.)).abs() < px(1.) && (moved.y - px(20.)).abs() < px(1.));
        assert_eq!(window.read(|view| view.camera.zoom), zoom);
        assert!(window.clicked.borrow().is_empty());
    }

    #[gpui::test]
    fn a_time_lapse_adds_dots_from_old_to_new(cx: &mut TestAppContext) {
        let mut window = Harness::new(star(30), cx);
        window
            .view
            .update(&mut window.cx, |view, cx| view.toggle_lapse(cx));
        assert_eq!(window.read(GraphView::shown), 1);
        let mut last = 1;
        while window.read(GraphView::is_playing) {
            window.cx.executor().advance_clock(LAPSE_TICK);
            window.frame();
            let shown = window.read(GraphView::shown);
            assert!(shown >= last);
            last = shown;
        }
        assert_eq!(last, 30);
    }

    #[gpui::test]
    fn a_new_page_leaves_the_others_in_place(cx: &mut TestAppContext) {
        let graph = star(5);
        let mut window = Harness::new(graph.clone(), cx);
        let before = window.read(|view| view.positions.clone());
        let mut renamed = graph;
        renamed.nodes[1].label = "Renamed".into();
        window.view.update(&mut window.cx, |view, cx| {
            view.show(renamed, cx);
            // Only a name changed, so nothing moves.
            assert!(matches!(&view.engine, Engine::Here(now) if now.is_still()));
            assert_eq!(view.positions, before);
        });
        let fewer = star(3);
        window.view.update(&mut window.cx, |view, cx| {
            view.show(fewer, cx);
            assert_eq!(view.positions.len(), 3);
        });
        window.settle();
    }
}
