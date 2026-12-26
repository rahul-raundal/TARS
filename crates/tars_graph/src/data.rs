//! Turns pages and their links into dots and lines.
//!
//! This module must not use GPUI, so it can run on any thread.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use jiff::Timestamp;
use tars_core::{Color, FileHash, PageId, Tag};

use crate::settings::GraphSettings;

/// What a dot stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NodeKey {
    Page(PageId),
    /// A page that a link names but that doesn't exist.
    Missing(Arc<str>),
    Tag(Tag),
    File(FileHash),
}

/// A page, as the owner of the graph knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphPage {
    pub page: PageId,
    pub title: Arc<str>,
    pub created: Timestamp,
    pub tags: Vec<Tag>,
    /// Each file on the page, with its name.
    pub files: Vec<(FileHash, Arc<str>)>,
    pub links: Vec<GraphTarget>,
    /// Whether it is in a folder that the user left out.
    pub hidden: bool,
}

/// Where a line from a page goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphTarget {
    Page(PageId),
    /// A page inside this one.
    SubPage(PageId),
    /// No page has this title.
    Missing(Arc<str>),
}

/// The pages to draw, and what the searches in the settings found.
#[derive(Debug, Default)]
pub struct GraphSource {
    pub pages: Vec<GraphPage>,
    /// `None` shows every page.
    pub found: Option<HashSet<PageId>>,
    /// In the order of the groups in the settings.
    pub groups: Vec<(Color, HashSet<PageId>)>,
    /// Shows only what is around this page.
    pub center: Option<PageId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub key: NodeKey,
    pub label: Arc<str>,
    pub created: Timestamp,
    /// How many pages link to it, whether they are shown or not.
    pub incoming: u32,
    pub color: Option<Color>,
}

/// A line between two dots, by their place in [`Graph::nodes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub from: u32,
    pub to: u32,
    /// Whether the pages link to each other.
    pub both_ways: bool,
}

/// Dots and lines, ready to lay out and draw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Graph {
    /// Oldest first.
    pub nodes: Vec<Node>,
    pub lines: Vec<Line>,
    /// The dot of the page that the graph is about.
    pub center: Option<usize>,
    /// Where the neighbours of each dot start in `neighbors`, and the end.
    starts: Vec<u32>,
    neighbors: Vec<u32>,
}

/// A title that is typed differently is still the same missing page.
fn same_title(title: &str) -> Arc<str> {
    title.trim().to_lowercase().into()
}

#[derive(Default)]
struct Builder {
    nodes: Vec<Node>,
    index: HashMap<NodeKey, u32>,
    lines: Vec<Line>,
    line_index: HashMap<(u32, u32), usize>,
}

impl Builder {
    fn add_node(&mut self, key: NodeKey, label: &Arc<str>, created: Timestamp) -> u32 {
        // Missing pages are found by title, but keep how it was typed.
        let found_by = match &key {
            NodeKey::Missing(title) => NodeKey::Missing(same_title(title)),
            NodeKey::Page(_) | NodeKey::Tag(_) | NodeKey::File(_) => key.clone(),
        };
        let next = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        let index = *self.index.entry(found_by).or_insert(next);
        if index == next {
            self.nodes.push(Node {
                key,
                label: label.clone(),
                created,
                incoming: 0,
                color: None,
            });
        } else {
            let node = &mut self.nodes[index as usize];
            node.created = node.created.min(created);
        }
        index
    }

    fn add_line(&mut self, from: u32, to: u32) {
        if from == to {
            return;
        }
        let key = (from.min(to), from.max(to));
        match self.line_index.get(&key) {
            Some(line) => {
                let line = &mut self.lines[*line];
                line.both_ways |= line.from == to;
            }
            None => {
                self.line_index.insert(key, self.lines.len());
                self.lines.push(Line {
                    from,
                    to,
                    both_ways: false,
                });
            }
        }
    }
}

impl Graph {
    pub fn new(source: &GraphSource, settings: &GraphSettings) -> Self {
        let mut builder = Builder::default();
        let shown = |page: &&GraphPage| {
            Some(page.page) == source.center
                || (!page.hidden
                    && source
                        .found
                        .as_ref()
                        .is_none_or(|found| found.contains(&page.page)))
        };
        for page in source.pages.iter().filter(shown) {
            let node = builder.add_node(NodeKey::Page(page.page), &page.title, page.created);
            builder.nodes[node as usize].color = source
                .groups
                .iter()
                .find(|(_, pages)| pages.contains(&page.page))
                .map(|(color, _)| *color);
        }
        let mut incoming: HashMap<&NodeKey, u32> = HashMap::new();
        let mut keys = Vec::new();
        for page in &source.pages {
            let mut linked = HashSet::new();
            let from = builder.index.get(&NodeKey::Page(page.page)).copied();
            for target in &page.links {
                let (key, counts) = match target {
                    GraphTarget::Page(to) => (NodeKey::Page(*to), true),
                    GraphTarget::SubPage(to) if settings.sub_pages => (NodeKey::Page(*to), false),
                    GraphTarget::Missing(title) if !settings.existing_only => {
                        if from.is_some() {
                            let key = NodeKey::Missing(title.clone());
                            builder.add_node(key, title, page.created);
                        }
                        (NodeKey::Missing(same_title(title)), true)
                    }
                    GraphTarget::SubPage(_) | GraphTarget::Missing(_) => continue,
                };
                let to = builder.index.get(&key).copied();
                if let (Some(from), Some(to)) = (from, to) {
                    builder.add_line(from, to);
                }
                if counts && key != NodeKey::Page(page.page) {
                    linked.insert(key);
                }
            }
            if settings.tags {
                for tag in &page.tags {
                    let key = NodeKey::Tag(tag.clone());
                    if let Some(from) = from {
                        let label = format!("#{}", tag.as_str()).into();
                        let to = builder.add_node(key.clone(), &label, page.created);
                        builder.add_line(from, to);
                    }
                    linked.insert(key);
                }
            }
            if settings.attachments {
                for (file, name) in &page.files {
                    let key = NodeKey::File(file.clone());
                    if let Some(from) = from {
                        let to = builder.add_node(key.clone(), name, page.created);
                        builder.add_line(from, to);
                    }
                    linked.insert(key);
                }
            }
            keys.extend(linked);
        }
        for key in &keys {
            *incoming.entry(key).or_default() += 1;
        }
        for (key, count) in incoming {
            if let Some(index) = builder.index.get(key) {
                builder.nodes[*index as usize].incoming = count;
            }
        }

        let Builder { nodes, lines, .. } = builder;
        let center = source.center.map(NodeKey::Page);
        let center = nodes
            .iter()
            .position(|node| Some(&node.key) == center.as_ref());
        let (keep, lines) = match center {
            Some(center) => around(center, nodes.len(), lines, settings),
            // The page may have just been deleted.
            None if source.center.is_some() => return Self::default(),
            None => (vec![true; nodes.len()], lines),
        };
        Self::arrange(nodes, lines, keep, center, settings.orphans)
    }

    /// Leaves out what isn't kept and sorts the rest by age.
    fn arrange(
        nodes: Vec<Node>,
        lines: Vec<Line>,
        mut keep: Vec<bool>,
        center: Option<usize>,
        orphans: bool,
    ) -> Self {
        if !orphans {
            let mut linked = vec![false; nodes.len()];
            for line in &lines {
                linked[line.from as usize] = true;
                linked[line.to as usize] = true;
            }
            for (index, keep) in keep.iter_mut().enumerate() {
                *keep &= linked[index] || center == Some(index);
            }
        }
        let mut order: Vec<usize> = (0..nodes.len()).filter(|index| keep[*index]).collect();
        order.sort_by_key(|index| nodes[*index].created);
        let mut place = vec![0; nodes.len()];
        for (new, old) in (0_u32..).zip(&order) {
            place[*old] = new;
        }
        let lines: Vec<_> = lines
            .into_iter()
            .map(|line| Line {
                from: place[line.from as usize],
                to: place[line.to as usize],
                ..line
            })
            .collect();
        let mut nodes: Vec<_> = nodes.into_iter().map(Some).collect();
        let nodes: Vec<_> = order
            .iter()
            .filter_map(|index| nodes[*index].take())
            .collect();
        let (starts, neighbors) = neighbors(nodes.len(), &lines);
        Self {
            nodes,
            lines,
            center: center.map(|center| place[center] as usize),
            starts,
            neighbors,
        }
    }

    /// The dots that a line joins to this one.
    pub fn neighbors(&self, node: usize) -> &[u32] {
        match self.starts.get(node..node + 2) {
            Some(&[start, end]) => &self.neighbors[start as usize..end as usize],
            _ => &[],
        }
    }

    /// Whether both have the same dots and lines. Names and colours may differ.
    pub fn has_same_shape(&self, other: &Self) -> bool {
        self.lines == other.lines
            && self.nodes.len() == other.nodes.len()
            && self
                .nodes
                .iter()
                .zip(&other.nodes)
                .all(|(a, b)| a.key == b.key)
    }
}

/// Walks along the lines from the middle, as far as the settings say. Returns
/// which dots were reached and which lines to draw.
fn around(
    center: usize,
    count: usize,
    lines: Vec<Line>,
    settings: &GraphSettings,
) -> (Vec<bool>, Vec<Line>) {
    let around = settings.around;
    let mut reached = vec![false; count];
    let mut used = vec![false; lines.len()];
    let mut touching: Vec<Vec<u32>> = vec![Vec::new(); count];
    for (index, line) in (0_u32..).zip(&lines) {
        touching[line.from as usize].push(index);
        touching[line.to as usize].push(index);
    }
    reached[center] = true;
    let mut edge = vec![center];
    for _ in 0..around.depth {
        let mut next = Vec::new();
        for node in edge {
            for index in &touching[node] {
                let line = lines[*index as usize];
                let is_from = line.from as usize == node;
                let goes_out = is_from || line.both_ways;
                let comes_in = !is_from || line.both_ways;
                if !(goes_out && around.outgoing || comes_in && around.incoming) {
                    continue;
                }
                let other = if is_from { line.to } else { line.from } as usize;
                if !reached[other] {
                    reached[other] = true;
                    used[*index as usize] = true;
                    next.push(other);
                } else if other == center {
                    used[*index as usize] = true;
                }
            }
        }
        edge = next;
    }
    let is_drawn = |index: usize, line: &Line| {
        used[index]
            || (around.neighbors && reached[line.from as usize] && reached[line.to as usize])
    };
    let lines = lines
        .iter()
        .enumerate()
        .filter(|(index, line)| is_drawn(*index, line))
        .map(|(_, line)| *line)
        .collect();
    (reached, lines)
}

fn neighbors(count: usize, lines: &[Line]) -> (Vec<u32>, Vec<u32>) {
    let mut starts = vec![0_u32; count + 1];
    for line in lines {
        starts[line.from as usize + 1] += 1;
        starts[line.to as usize + 1] += 1;
    }
    for index in 1..starts.len() {
        starts[index] += starts[index - 1];
    }
    let mut next = starts.clone();
    let mut neighbors = vec![0; lines.len() * 2];
    for line in lines {
        for (at, other) in [(line.from, line.to), (line.to, line.from)] {
            let slot = &mut next[at as usize];
            neighbors[*slot as usize] = other;
            *slot += 1;
        }
    }
    (starts, neighbors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Around;

    /// Pages named by a letter. `links` holds pairs such as `ab` for a to b.
    struct Pages(Vec<GraphPage>);

    impl Pages {
        fn new(names: &str, links: &[&str]) -> Self {
            let mut pages: Vec<_> = names
                .chars()
                .enumerate()
                .map(|(age, name)| GraphPage {
                    page: PageId::new(),
                    title: name.to_string().into(),
                    created: Timestamp::from_second(i64::try_from(age).unwrap()).unwrap(),
                    tags: Vec::new(),
                    files: Vec::new(),
                    links: Vec::new(),
                    hidden: false,
                })
                .collect();
            for link in links {
                let find = |at: usize| names.find(&link[at..=at]).unwrap();
                let to = pages[find(1)].page;
                pages[find(0)].links.push(GraphTarget::Page(to));
            }
            Self(pages)
        }

        fn page(&mut self, name: &str) -> &mut GraphPage {
            self.0.iter_mut().find(|page| &*page.title == name).unwrap()
        }

        fn id(&mut self, name: &str) -> PageId {
            self.page(name).page
        }

        fn graph(&self, settings: &GraphSettings) -> Graph {
            self.with(settings, |_| {})
        }

        fn with(&self, settings: &GraphSettings, change: impl FnOnce(&mut GraphSource)) -> Graph {
            let mut source = GraphSource {
                pages: self.0.clone(),
                ..GraphSource::default()
            };
            change(&mut source);
            Graph::new(&source, settings)
        }
    }

    fn names(graph: &Graph) -> String {
        let labels: Vec<_> = graph.nodes.iter().map(|node| &*node.label).collect();
        labels.join(" ")
    }

    fn lines(graph: &Graph) -> String {
        let label = |node: u32| &*graph.nodes[node as usize].label;
        let mut lines: Vec<_> = graph
            .lines
            .iter()
            .map(|line| {
                let arrow = if line.both_ways { "=" } else { ">" };
                format!("{}{arrow}{}", label(line.from), label(line.to))
            })
            .collect();
        lines.sort();
        lines.join(" ")
    }

    #[test]
    fn pages_become_dots_and_links_become_lines() {
        let pages = Pages::new("abc", &["ab", "ab", "ba", "cb", "cc"]);
        let graph = pages.graph(&GraphSettings::default());
        assert_eq!(names(&graph), "a b c");
        assert_eq!(lines(&graph), "a=b c>b");
        let incoming: Vec<_> = graph.nodes.iter().map(|node| node.incoming).collect();
        assert_eq!(incoming, [1, 2, 0]);
        assert_eq!(graph.neighbors(1), [0, 2]);
        assert!(graph.neighbors(9).is_empty());
    }

    #[test]
    fn missing_pages_and_tags_can_be_hidden() {
        let mut pages = Pages::new("ab", &[]);
        let missing = |title: &str| GraphTarget::Missing(title.into());
        pages.page("a").links.push(missing("Later"));
        pages.page("b").links.push(missing(" later"));
        pages.page("b").tags.push("work".parse().unwrap());
        let mut settings = GraphSettings {
            tags: true,
            ..GraphSettings::default()
        };
        let graph = pages.graph(&settings);
        assert_eq!(names(&graph), "a Later b #work");
        assert_eq!(lines(&graph), "a>Later b>#work b>Later");
        assert_eq!(graph.nodes[1].incoming, 2);
        settings.tags = false;
        settings.existing_only = true;
        assert_eq!(names(&pages.graph(&settings)), "a b");
    }

    #[test]
    fn a_file_on_two_pages_is_one_dot() {
        let mut pages = Pages::new("ab", &[]);
        let hash: FileHash = "ab".repeat(32).parse().unwrap();
        for page in ["a", "b"] {
            let file = (hash.clone(), "photo.png".into());
            pages.page(page).files.push(file);
        }
        let mut settings = GraphSettings::default();
        assert_eq!(names(&pages.graph(&settings)), "a b");
        settings.attachments = true;
        let graph = pages.graph(&settings);
        assert_eq!(names(&graph), "a photo.png b");
        assert_eq!(graph.nodes[1].incoming, 2);
    }

    #[test]
    fn sub_pages_have_a_line_of_their_own() {
        let mut pages = Pages::new("ab", &[]);
        let inside = pages.id("b");
        pages.page("a").links.push(GraphTarget::SubPage(inside));
        let mut settings = GraphSettings::default();
        let graph = pages.graph(&settings);
        assert_eq!(lines(&graph), "a>b");
        // Being inside a page is not a link to it.
        assert_eq!(graph.nodes[1].incoming, 0);
        settings.sub_pages = false;
        assert_eq!(lines(&pages.graph(&settings)), "");
    }

    #[test]
    fn filters_leave_out_pages_folders_and_orphans() {
        let mut pages = Pages::new("abcd", &["ab", "bc"]);
        pages.page("c").hidden = true;
        let mut settings = GraphSettings::default();
        assert_eq!(names(&pages.graph(&settings)), "a b d");
        settings.orphans = false;
        assert_eq!(names(&pages.graph(&settings)), "a b");
        settings.orphans = true;
        let found = HashSet::from([pages.id("a"), pages.id("c"), pages.id("d")]);
        let graph = pages.with(&settings, |source| source.found = Some(found));
        assert_eq!(names(&graph), "a d");
        assert_eq!(lines(&graph), "");
    }

    #[test]
    fn the_first_group_gives_the_colour() {
        let mut pages = Pages::new("abc", &[]);
        let (a, b) = (pages.id("a"), pages.id("b"));
        let graph = pages.with(&GraphSettings::default(), |source| {
            source.groups = vec![
                (Color::Red, HashSet::from([a])),
                (Color::Blue, HashSet::from([a, b])),
            ];
        });
        let colors: Vec<_> = graph.nodes.iter().map(|node| node.color).collect();
        assert_eq!(colors, [Some(Color::Red), Some(Color::Blue), None]);
    }

    #[test]
    fn the_graph_around_a_page_follows_its_links() {
        // a → b → c → d, e → b, and a → e joins two neighbours of b.
        let mut pages = Pages::new("abcdef", &["ab", "bc", "cd", "eb", "ae"]);
        let center = pages.id("b");
        let around = |change: fn(&mut Around)| {
            let mut settings = GraphSettings::default();
            change(&mut settings.around);
            let graph = pages.with(&settings, |source| source.center = Some(center));
            assert_eq!(&*graph.nodes[graph.center.unwrap()].label, "b");
            format!("{} | {}", names(&graph), lines(&graph))
        };
        assert_eq!(around(|_| {}), "a b c e | a>b b>c e>b");
        assert_eq!(
            around(|around| around.neighbors = true),
            "a b c e | a>b a>e b>c e>b"
        );
        assert_eq!(around(|around| around.incoming = false), "b c | b>c");
        assert_eq!(around(|around| around.outgoing = false), "a b e | a>b e>b");
        assert_eq!(
            around(|around| around.depth = 2),
            "a b c d e | a>b b>c c>d e>b"
        );
    }

    #[test]
    fn the_page_in_the_middle_is_always_shown() {
        let mut pages = Pages::new("ab", &["ab"]);
        pages.page("a").hidden = true;
        let center = pages.id("a");
        let settings = GraphSettings {
            orphans: false,
            ..GraphSettings::default()
        };
        let graph = pages.with(&settings, |source| {
            source.center = Some(center);
            source.found = Some(HashSet::new());
        });
        assert_eq!(names(&graph), "a");
        let gone = pages.with(&settings, |source| source.center = Some(PageId::new()));
        assert_eq!(gone, Graph::default());
    }
}
