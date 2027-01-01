use url::{Host, Url};
use zeroize::Zeroizing;

use crate::Result;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("the address must start with https:// and name only the project")]
    Address,
    #[error("the key has characters that a key never has")]
    Key,
    #[cfg(windows)]
    #[error("no answer from the project")]
    Network(#[from] windows::core::Error),
    #[error("sync only works on Windows")]
    NotSupported,
}

/// A key that opens everything in a project. It is never shown, not even in an
/// error or a log.
pub struct SecretKey(
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "only the Windows client sends it")
    )]
    Zeroizing<String>,
);

impl SecretKey {
    pub fn new(key: Zeroizing<String>) -> Result<Self> {
        let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"_-.".contains(&byte);
        if key.is_empty() || !key.bytes().all(is_plain) {
            return Err(SyncError::Key);
        }
        Ok(Self(key))
    }
}

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretKey(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Patch,
    Delete,
}

impl Method {
    #[cfg(windows)]
    fn name(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub method: Method,
    /// Such as `/rest/v1/rpc/tars_pull`, with what comes after a `?`.
    pub path: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    /// The kind, such as `application/json`, and the bytes.
    pub body: Option<(&'a str, &'a [u8])>,
}

/// What the project said, also if it refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    #[must_use]
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Only the computer itself may be reached without encryption, for tests.
fn checked(address: &str) -> Result<Url> {
    let url = Url::parse(address.trim()).map_err(|_| SyncError::Address)?;
    let is_local = matches!(url.host(), Some(Host::Ipv4(address)) if address.is_loopback());
    let is_safe = url.scheme() == "https" || (url.scheme() == "http" && is_local);
    let is_bare = url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    if is_safe && is_bare && url.host().is_some() {
        Ok(url)
    } else {
        Err(SyncError::Address)
    }
}

/// Talks to one project. Every call blocks.
#[cfg(windows)]
#[derive(Debug)]
pub struct Client {
    address: Url,
    http: windows::Web::Http::HttpClient,
}

#[cfg(windows)]
impl Client {
    /// `name` is what the client calls itself. Supabase refuses secret keys from
    /// anything that sounds like a browser.
    pub fn new(address: &str, key: &SecretKey, name: &str) -> Result<Self> {
        use windows::{
            Web::Http::{
                Filters::{
                    HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior,
                    HttpCookieUsageBehavior,
                },
                HttpClient,
            },
            core::HSTRING,
        };

        let address = checked(address)?;
        let filter = HttpBaseProtocolFilter::new()?;
        filter.SetAllowUI(false)?;
        // Otherwise the key would follow to wherever an answer points.
        filter.SetAllowAutoRedirect(false)?;
        filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies)?;
        let cache = filter.CacheControl()?;
        cache.SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
        cache.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
        let http = HttpClient::Create(&filter)?;
        let headers = http.DefaultRequestHeaders()?;
        headers.UserAgent()?.TryParseAdd(&HSTRING::from(name))?;
        // Not as `Authorization`, as these keys aren't tokens that can be read.
        headers.Append(&HSTRING::from("apikey"), &HSTRING::from(key.0.as_str()))?;
        Ok(Self { address, http })
    }

    pub fn send(&self, request: Request<'_>) -> Result<Answer> {
        use windows::{
            Foundation::Uri,
            Storage::Streams::{DataReader, DataWriter},
            Web::Http::{
                Headers::HttpMediaTypeHeaderValue, HttpBufferContent, HttpMethod,
                HttpRequestMessage,
            },
            core::HSTRING,
        };

        let url = self
            .address
            .join(request.path)
            .map_err(|_| SyncError::Address)?;
        // A path such as `//other.example` would lead to another computer.
        if url.origin() != self.address.origin() {
            return Err(SyncError::Address);
        }
        let message = HttpRequestMessage::Create(
            &HttpMethod::Create(&HSTRING::from(request.method.name()))?,
            &Uri::CreateUri(&HSTRING::from(url.as_str()))?,
        )?;
        for (name, value) in request.headers {
            message
                .Headers()?
                .Append(&HSTRING::from(*name), &HSTRING::from(*value))?;
        }
        if let Some((kind, bytes)) = request.body {
            let writer = DataWriter::new()?;
            writer.WriteBytes(bytes)?;
            let content = HttpBufferContent::CreateFromBuffer(&writer.DetachBuffer()?)?;
            content
                .Headers()?
                .SetContentType(&HttpMediaTypeHeaderValue::Create(&HSTRING::from(kind))?)?;
            message.SetContent(&content)?;
        }
        let response = self.http.SendRequestAsync(&message)?.join()?;
        let content = response.Content()?.ReadAsBufferAsync()?.join()?;
        let mut body = vec![0; content.Length()? as usize];
        DataReader::FromBuffer(&content)?.ReadBytes(&mut body)?;
        Ok(Answer {
            status: response.StatusCode()?.0.cast_unsigned() as u16,
            body,
        })
    }
}

#[cfg(not(windows))]
#[derive(Debug)]
pub struct Client;

#[cfg(not(windows))]
impl Client {
    pub fn new(address: &str, _key: &SecretKey, _name: &str) -> Result<Self> {
        checked(address)?;
        Err(SyncError::NotSupported)
    }

    pub fn send(&self, _request: Request<'_>) -> Result<Answer> {
        Err(SyncError::NotSupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_addresses_of_a_project_are_taken() {
        for good in [
            "https://abc.supabase.co",
            " https://abc.supabase.co/ ",
            "http://127.0.0.1:5000",
        ] {
            assert!(checked(good).is_ok(), "{good}");
        }
        for bad in [
            "http://abc.supabase.co",
            "abc.supabase.co",
            "https://abc.supabase.co/rest/v1",
            "https://abc.supabase.co/?a=b",
            "https://me:secret@abc.supabase.co",
            "http://127.0.0.1.example.com",
            "",
        ] {
            assert!(checked(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_key_is_never_shown() {
        let key = SecretKey::new(Zeroizing::new("sb_secret_abc".into())).unwrap();
        assert_eq!(format!("{key:?}"), "SecretKey(..)");
        assert!(SecretKey::new(Zeroizing::new("a\r\nb: c".into())).is_err());
        assert!(SecretKey::new(Zeroizing::new(String::new())).is_err());
    }

    #[cfg(windows)]
    mod with_a_server {
        use std::{
            io::{Read as _, Write as _},
            net::TcpListener,
            sync::mpsc,
        };

        use super::*;

        /// Answers one request on this computer, and says what was asked. `end`
        /// is how the request ends, as headers and body may arrive apart.
        fn server(end: &'static str, answer: &'static str) -> (Client, mpsc::Receiver<String>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            let (asked, questions) = mpsc::channel();
            std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut question = Vec::new();
                let mut piece = [0; 4096];
                while !question.ends_with(end.as_bytes()) {
                    let length = stream.read(&mut piece).unwrap();
                    assert_ne!(length, 0, "the request stopped early");
                    question.extend_from_slice(&piece[..length]);
                }
                stream.write_all(answer.as_bytes()).unwrap();
                asked.send(String::from_utf8(question).unwrap()).unwrap();
            });
            let key = SecretKey::new(Zeroizing::new("sb_secret_abc".into())).unwrap();
            (Client::new(&address, &key, "Tars").unwrap(), questions)
        }

        const GET: Request<'_> = Request {
            method: Method::Get,
            path: "/rest/v1/a?b=c",
            headers: &[],
            body: None,
        };

        #[test]
        fn a_request_has_the_key_the_name_and_the_body() {
            let (client, questions) = server(
                "the end",
                "HTTP/1.1 409 Conflict\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno",
            );
            let answer = client
                .send(Request {
                    method: Method::Post,
                    headers: &[("Prefer", "return=representation")],
                    body: Some(("application/json", b"the end")),
                    ..GET
                })
                .unwrap();
            assert_eq!(answer.status, 409);
            assert_eq!(answer.body, b"no");
            assert!(!answer.is_success());
            let question = questions.recv().unwrap();
            assert!(question.starts_with("POST /rest/v1/a?b=c HTTP/1.1\r\n"));
            let question = question.to_lowercase();
            for line in [
                "apikey: sb_secret_abc\r\n",
                "user-agent: tars\r\n",
                "prefer: return=representation\r\n",
                "content-type: application/json\r\n",
            ] {
                assert!(question.contains(line), "{line} is missing");
            }
            assert!(!question.contains("authorization"));
        }

        #[test]
        fn the_key_does_not_follow_to_another_address() {
            let (client, _questions) = server(
                "\r\n\r\n",
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            assert_eq!(client.send(GET).unwrap().status, 302);
            let elsewhere = Request {
                path: "//127.0.0.1:1/",
                ..GET
            };
            assert!(matches!(client.send(elsewhere), Err(SyncError::Address)));
        }

        #[test]
        fn no_connection_is_an_error() {
            let key = SecretKey::new(Zeroizing::new("sb_secret_abc".into())).unwrap();
            let client = Client::new("http://127.0.0.1:1", &key, "Tars").unwrap();
            assert!(matches!(client.send(GET), Err(SyncError::Network(_))));
        }
    }
}
