//! What a web page says about itself, and names for files from the web.

use html5ever::{ParseOpts, parse_document, tendril::TendrilSink as _};
use markup5ever_rcdom::{NodeData, RcDom};
use url::Url;

/// Longer titles and descriptions are cut.
const LONGEST: usize = 300;
const LONGEST_NAME: usize = 120;

/// The title and pictures of a web page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebPageInfo {
    pub title: Option<String>,
    pub description: Option<String>,
    /// The addresses of its small icon, best first.
    pub icons: Vec<String>,
    /// The address of the picture that stands for it.
    pub picture: Option<String>,
}

fn tidy(text: &str) -> Option<String> {
    let mut tidy = String::new();
    for word in text.split_whitespace() {
        if tidy.chars().count() + word.chars().count() > LONGEST {
            tidy.push('…');
            break;
        }
        if !tidy.is_empty() {
            tidy.push(' ');
        }
        tidy.push_str(word);
    }
    (!tidy.is_empty()).then_some(tidy)
}

/// Reads the head of a web page. `address` is where it was.
pub fn web_page_info(html: &str, address: &str) -> WebPageInfo {
    let page = parse_document(RcDom::default(), ParseOpts::default()).one(html);
    let base = Url::parse(address).ok();
    let full = |link: &str| {
        let url = base.as_ref()?.join(link.trim()).ok()?;
        matches!(url.scheme(), "http" | "https").then(|| url.to_string())
    };
    let mut own_title = None;
    let mut shared_title = None;
    let mut description = None;
    let mut shared_description = None;
    let mut icons = Vec::new();
    let mut picture = None;
    // The page has to outlive the search, as a dropped element drops its insides.
    let mut nodes = page.document.children.borrow().clone();
    while let Some(node) = nodes.pop() {
        if let NodeData::Element { name, attrs, .. } = &node.data {
            let attrs = attrs.borrow();
            let attribute = |wanted: &str| {
                let found = attrs.iter().find(|attr| &*attr.name.local == wanted)?;
                Some(found.value.to_string())
            };
            match &*name.local {
                "title" if own_title.is_none() => {
                    let text: String = node
                        .children
                        .borrow()
                        .iter()
                        .filter_map(|child| match &child.data {
                            NodeData::Text { contents } => Some(contents.borrow().to_string()),
                            _ => None,
                        })
                        .collect();
                    own_title = tidy(&text);
                }
                "meta" => {
                    let key = attribute("property").or_else(|| attribute("name"));
                    let content = attribute("content");
                    if let (Some(key), Some(content)) = (key, content) {
                        let slot = match key.to_ascii_lowercase().as_str() {
                            "og:title" => &mut shared_title,
                            "og:description" => &mut shared_description,
                            "description" => &mut description,
                            "og:image" | "og:image:url" | "twitter:image" => {
                                picture = picture.or_else(|| full(&content));
                                continue;
                            }
                            _ => continue,
                        };
                        if slot.is_none() {
                            *slot = tidy(&content);
                        }
                    }
                }
                "link" => {
                    let kind = attribute("rel").unwrap_or_default().to_ascii_lowercase();
                    let is_icon = kind
                        .split_ascii_whitespace()
                        .any(|kind| kind == "icon" || kind == "apple-touch-icon");
                    if let Some(link) = attribute("href").filter(|_| is_icon) {
                        icons.extend(full(&link));
                    }
                }
                // Drawings can have titles of their own.
                "svg" => continue,
                _ => {}
            }
        }
        nodes.extend(node.children.borrow().iter().rev().cloned());
    }
    icons.extend(full("/favicon.ico"));
    WebPageInfo {
        title: shared_title.or(own_title),
        description: shared_description.or(description),
        icons,
        picture,
    }
}

/// The ending of a file of this kind, such as `png` for `image/png`.
fn ending(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/bmp" => "bmp",
        "image/x-icon" | "image/vnd.microsoft.icon" => "ico",
        "application/pdf" => "pdf",
        "video/mp4" => "mp4",
        "audio/mpeg" => "mp3",
        "text/html" => "html",
        "text/plain" => "txt",
        _ => return None,
    })
}

/// What to call a file that was downloaded from `address`. `kind` is such as
/// `image/png`.
pub fn name_from_address(address: &str, kind: &str) -> String {
    let url = Url::parse(address).ok();
    let last = url
        .as_ref()
        .and_then(|url| url.path_segments()?.rfind(|part| !part.is_empty()))
        .map(decode)
        .unwrap_or_default();
    let mut name = safe_file_name(&last);
    let has_ending = name
        .rsplit_once('.')
        .is_some_and(|(_, ending)| (1..=5).contains(&ending.len()));
    if !has_ending && let Some(ending) = ending(kind) {
        name.push('.');
        name.push_str(ending);
    }
    name
}

/// Turns `%20` and the like back into what they mean.
fn decode(part: &str) -> String {
    let mut bytes = Vec::with_capacity(part.len());
    let mut rest = part.as_bytes();
    while let [first, after @ ..] = rest {
        let hex = |digit: u8| char::from(digit).to_digit(16);
        if let (b'%', [high, low, after @ ..]) = (first, after)
            && let (Some(high), Some(low)) = (hex(*high), hex(*low))
        {
            bytes.push((high * 16 + low) as u8);
            rest = after;
        } else {
            bytes.push(*first);
            rest = after;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A name that Windows accepts and that can't lead to another folder.
pub fn safe_file_name(name: &str) -> String {
    const NOT_ALLOWED: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    /// Names that mean a device in Windows, with any ending.
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

    let name: String = name
        .chars()
        .map(|char| {
            if char.is_control() || NOT_ALLOWED.contains(&char) {
                '_'
            } else {
                char
            }
        })
        .collect();
    // Windows drops these from the end, and a name can't be only dots.
    let name = name.trim().trim_end_matches(['.', ' ']);
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, Some(ending)),
        _ => (name, None),
    };
    let first = stem.split('.').next().unwrap_or(stem).to_ascii_lowercase();
    let is_port = |name: &str| {
        name.strip_prefix("com")
            .or_else(|| name.strip_prefix("lpt"))
            .is_some_and(|number| number.len() == 1 && number.as_bytes()[0].is_ascii_digit())
    };
    let mut safe = String::new();
    if stem.is_empty() || DEVICES.contains(&first.as_str()) || is_port(&first) {
        safe.push_str("file");
    }
    if !stem.is_empty() {
        if !safe.is_empty() {
            safe.push(' ');
        }
        safe.extend(stem.chars().take(LONGEST_NAME));
    }
    if let Some(ending) = ending {
        safe.push('.');
        safe.extend(ending.chars().take(LONGEST_NAME));
    }
    safe
}

/// Whether opening a file would run it as a program.
pub fn is_program(name: &str) -> bool {
    const PROGRAMS: [&str; 34] = [
        "appref-ms",
        "application",
        "bat",
        "chm",
        "cmd",
        "com",
        "cpl",
        "exe",
        "gadget",
        "hta",
        "inf",
        "jar",
        "js",
        "jse",
        "lnk",
        "msc",
        "msi",
        "msp",
        "mst",
        "pif",
        "ps1",
        "ps1xml",
        "psc1",
        "py",
        "pyw",
        "reg",
        "scf",
        "scr",
        "url",
        "vb",
        "vbe",
        "vbs",
        "ws",
        "wsf",
    ];
    name.trim_end_matches(['.', ' '])
        .rsplit_once('.')
        .is_some_and(|(_, ending)| {
            let ending = ending.to_ascii_lowercase();
            PROGRAMS.contains(&ending.as_str())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_title_and_picture_of_a_page_are_found() {
        let html = r#"<html><head>
            <title> The  page </title>
            <meta property="og:title" content="A &amp; B">
            <meta name="description" content="What it is">
            <meta property="og:image" content="/big.png">
            <link rel="shortcut icon" href="icon.svg">
            </head><body><svg><title>No</title></svg></body></html>"#;
        let info = web_page_info(html, "https://example.com/a/b");
        assert_eq!(info.title.as_deref(), Some("A & B"));
        assert_eq!(info.description.as_deref(), Some("What it is"));
        assert_eq!(info.picture.as_deref(), Some("https://example.com/big.png"));
        assert_eq!(
            info.icons,
            [
                "https://example.com/a/icon.svg",
                "https://example.com/favicon.ico"
            ]
        );
        let plain = web_page_info("<title>Only this</title>", "https://example.com");
        assert_eq!(plain.title.as_deref(), Some("Only this"));
    }

    #[test]
    fn pictures_must_be_on_the_web() {
        let html = r#"<meta property="og:image" content="file:///C:/secret.png">"#;
        assert_eq!(web_page_info(html, "https://example.com").picture, None);
    }

    #[test]
    fn downloaded_files_get_a_name_and_an_ending() {
        let name = |address, kind| name_from_address(address, kind);
        assert_eq!(name("https://a.b/c/my%20cat.png?x=1", ""), "my cat.png");
        assert_eq!(name("https://a.b/photo", "image/jpeg"), "photo.jpg");
        assert_eq!(name("https://a.b/", "image/png"), "file.png");
        assert_eq!(name("https://a.b/..%2F..%2Fx.exe", ""), ".._.._x.exe");
    }

    #[test]
    fn names_are_safe_in_windows() {
        assert_eq!(safe_file_name("a:b?.txt. "), "a_b_.txt");
        assert_eq!(safe_file_name("con.txt"), "file con.txt");
        assert_eq!(safe_file_name("COM1"), "file COM1");
        assert_eq!(safe_file_name(".."), "file");
        assert_eq!(safe_file_name("notes.tar.gz"), "notes.tar.gz");
    }

    #[test]
    fn programs_are_recognised() {
        assert!(is_program("setup.EXE"));
        assert!(is_program("letter.pdf.js"));
        assert!(is_program("trick.bat. "));
        assert!(!is_program("photo.jpg"));
        assert!(!is_program("exe"));
    }
}
