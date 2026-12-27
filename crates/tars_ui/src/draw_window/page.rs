//! What the page of the drawing window asks for, and what it sends.

use std::{borrow::Cow, io::Read as _, sync::Arc};

use futures_channel::mpsc::UnboundedSender;
use wry::http::{Method, Request, Response, StatusCode, header};

/// Windows shows it as `http://tars-draw.localhost/`.
pub(super) const SCHEME: &str = "tars-draw";
pub(super) const ADDRESS: &str = "tars-draw://localhost/";
pub(super) const ORIGIN: &str = "http://tars-draw.localhost/";

static SCRIPT: &[u8] = include_bytes!("../../drawing/drawing.js.gz");
static STYLE: &[u8] = include_bytes!("../../drawing/drawing.css.gz");
static FONTS: &[(&str, &[u8])] = &include!("../../drawing/fonts.rs");

/// The page may only load what is in Tars, so a drawing from somewhere else
/// can't tell anyone that it was opened.
const RULES: &str = "default-src 'none'; script-src 'self' 'nonce-tars'; \
    style-src 'self' 'unsafe-inline'; font-src 'self' data:; img-src 'self' data: blob:; \
    connect-src 'self' data: blob:; worker-src 'self' blob:; form-action 'none'; \
    base-uri 'none'; frame-ancestors 'none'";

/// What the page tells Tars.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Message {
    /// The drawing is on the screen.
    Ready,
    /// The drawing in the file can't be read. Nothing may be saved over it.
    Unreadable,
    Drawn(Drawn),
    /// The user pressed the keys to save. What was drawn came before.
    Save,
    /// The user pressed the keys to close the window.
    Close,
    /// Everything was sent, as Tars had asked.
    Finished,
    /// The picture could not be made.
    Failed,
}

/// What is on the drawing now.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Drawn {
    /// A PNG file with the drawing inside.
    Picture(Arc<[u8]>),
    Nothing,
}

/// Answers the page of one window.
pub(super) struct Host {
    /// The picture that is drawn on. `None` starts a new drawing.
    pub(super) picture: Option<Arc<[u8]>>,
    pub(super) is_dark: bool,
    pub(super) messages: UnboundedSender<Message>,
}

impl Host {
    pub(super) fn answer(&self, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
        let path = request.uri().path().to_owned();
        if request.method() == Method::POST {
            return self.take(&path, request.into_body());
        }
        match path.as_str() {
            "/" => answer("text/html; charset=utf-8", self.html().into_bytes()),
            "/drawing" => match &self.picture {
                Some(picture) => answer("image/png", picture.to_vec()),
                None => empty(StatusCode::NO_CONTENT),
            },
            "/drawing.js" => unpacked("text/javascript; charset=utf-8", SCRIPT),
            "/drawing.css" => unpacked("text/css; charset=utf-8", STYLE),
            path => match FONTS.iter().find(|(name, _)| *name == path) {
                Some((_, font)) => answer("font/woff2", *font),
                None => empty(StatusCode::NOT_FOUND),
            },
        }
    }

    fn take(&self, path: &str, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
        let message = match path {
            "/ready" => Message::Ready,
            "/unreadable" => Message::Unreadable,
            "/picture" => Message::Drawn(Drawn::Picture(body.into())),
            "/empty" => Message::Drawn(Drawn::Nothing),
            "/save" => Message::Save,
            "/close" => Message::Close,
            "/finished" => Message::Finished,
            "/failed" => Message::Failed,
            _ => return empty(StatusCode::NOT_FOUND),
        };
        match self.messages.unbounded_send(message) {
            Ok(()) => empty(StatusCode::NO_CONTENT),
            // The window is closing.
            Err(_) => empty(StatusCode::GONE),
        }
    }

    fn html(&self) -> String {
        let (class, dark) = if self.is_dark {
            ("dark", "true")
        } else {
            ("", "false")
        };
        format!(
            r#"<!doctype html>
<html lang="en">
<meta charset="utf-8">
<title>Drawing</title>
<link rel="stylesheet" href="/drawing.css">
<body class="{class}">
<div id="draw"></div>
<script nonce="tars">
window.tarsStart = {{ dark: {dark} }};
window.EXCALIDRAW_ASSET_PATH = "/";
</script>
<script type="module" src="/drawing.js"></script>
"#
        )
    }
}

fn answer(kind: &'static str, body: impl Into<Cow<'static, [u8]>>) -> Response<Cow<'static, [u8]>> {
    let made = Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::CONTENT_SECURITY_POLICY, RULES)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body.into());
    made.unwrap_or_else(|error| {
        tracing::error!("could not answer the drawing page: {error}");
        empty(StatusCode::INTERNAL_SERVER_ERROR)
    })
}

fn empty(status: StatusCode) -> Response<Cow<'static, [u8]>> {
    let mut response = Response::new(Cow::Borrowed([].as_slice()));
    *response.status_mut() = status;
    response
}

fn unpacked(kind: &'static str, packed: &[u8]) -> Response<Cow<'static, [u8]>> {
    let mut bytes = Vec::new();
    match flate2::read::GzDecoder::new(packed).read_to_end(&mut bytes) {
        Ok(_) => answer(kind, bytes),
        Err(error) => {
            tracing::error!("could not unpack the drawing page: {error}");
            empty(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_channel::mpsc;

    use super::*;

    fn host(picture: Option<&[u8]>) -> (Host, mpsc::UnboundedReceiver<Message>) {
        let (messages, received) = mpsc::unbounded();
        let host = Host {
            picture: picture.map(Into::into),
            is_dark: true,
            messages,
        };
        (host, received)
    }

    fn ask(host: &Host, method: Method, path: &str, body: &[u8]) -> Response<Cow<'static, [u8]>> {
        let request = Request::builder()
            .method(method)
            .uri(format!("{ORIGIN}{}", path.trim_start_matches('/')))
            .body(body.to_vec())
            .unwrap();
        host.answer(request)
    }

    fn text<'a>(response: &'a Response<Cow<'static, [u8]>>) -> &'a str {
        std::str::from_utf8(response.body()).unwrap()
    }

    #[test]
    fn the_page_has_everything_it_needs() {
        let (host, _received) = host(None);
        let page = ask(&host, Method::GET, "/", &[]);
        assert!(text(&page).contains("dark: true"));
        let rules = page.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        assert!(rules.starts_with("default-src 'none'"));
        assert!(!rules.contains("http"));
        let script = ask(&host, Method::GET, "/drawing.js", &[]);
        for path in [
            "/picture",
            "/empty",
            "/ready",
            "/save",
            "/close",
            "/finished",
        ] {
            assert!(text(&script).contains(path), "{path}");
        }
        assert!(
            !ask(&host, Method::GET, "/drawing.css", &[])
                .body()
                .is_empty()
        );
        for (path, _) in FONTS {
            let font = ask(&host, Method::GET, path, &[]);
            assert!(font.body().starts_with(b"wOF2"), "{path}");
        }
    }

    #[test]
    fn a_drawing_is_given_to_the_page_as_it_is() {
        let (new, _received) = host(None);
        let answer = ask(&new, Method::GET, "/drawing", &[]);
        assert_eq!(answer.status(), StatusCode::NO_CONTENT);
        let (old, _received) = host(Some(b"picture"));
        let answer = ask(&old, Method::GET, "/drawing", &[]);
        assert_eq!(answer.body().as_ref(), b"picture");
    }

    #[test]
    fn what_the_page_sends_arrives() {
        let (host, mut received) = host(None);
        let sent = [
            ("/ready", Message::Ready),
            (
                "/picture",
                Message::Drawn(Drawn::Picture(b"new".as_slice().into())),
            ),
            ("/empty", Message::Drawn(Drawn::Nothing)),
            ("/finished", Message::Finished),
        ];
        for (path, message) in sent {
            let body = if path == "/picture" {
                b"new".as_slice()
            } else {
                &[]
            };
            assert_eq!(
                ask(&host, Method::POST, path, body).status(),
                StatusCode::NO_CONTENT
            );
            assert_eq!(received.try_recv().unwrap(), message);
        }
        let unknown = ask(&host, Method::POST, "/other", &[]);
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        let secret = ask(&host, Method::GET, "/fonts/../../notes.db", &[]);
        assert_eq!(secret.status(), StatusCode::NOT_FOUND);
    }
}
