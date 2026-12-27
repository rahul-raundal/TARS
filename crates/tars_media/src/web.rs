use crate::Result;

/// Something downloaded from the web.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub bytes: Vec<u8>,
    /// Such as `image/png`.
    pub kind: String,
    /// Where it was in the end, after being sent on.
    pub url: String,
}

/// Downloads an `http` or `https` address, up to `most` bytes. Blocks. Only
/// call it for something that the user asked for.
#[cfg(windows)]
pub fn fetch(url: &str, most: u64) -> Result<Fetched> {
    download(&windows::Web::Http::HttpClient::new()?, url, most)
}

/// Like [`fetch`], for something private that changes: Windows keeps no copy of
/// it, gives no older one, and never asks for a password in a window.
#[cfg(windows)]
pub fn fetch_private(url: &str, most: u64) -> Result<Fetched> {
    use windows::Web::Http::{
        Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior},
        HttpClient,
    };

    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowUI(false)?;
    let cache = filter.CacheControl()?;
    cache.SetReadBehavior(HttpCacheReadBehavior::MostRecent)?;
    cache.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    download(&HttpClient::Create(&filter)?, url, most)
}

#[cfg(windows)]
fn download(client: &windows::Web::Http::HttpClient, url: &str, most: u64) -> Result<Fetched> {
    use windows::{
        Foundation::Uri,
        Storage::Streams::{Buffer, DataReader, InputStreamOptions},
        Web::Http::HttpCompletionOption,
        core::HSTRING,
    };

    use crate::MediaError;

    const PIECE: u32 = 256 * 1024;

    let too_large = || MediaError::TooLarge(most / (1024 * 1024));
    // Some sites refuse a program without a name.
    client
        .DefaultRequestHeaders()?
        .UserAgent()?
        .TryParseAdd(&HSTRING::from("Mozilla/5.0 (compatible; Tars)"))?;
    let response = client
        .GetWithOptionAsync(
            &Uri::CreateUri(&HSTRING::from(url))?,
            HttpCompletionOption::ResponseHeadersRead,
        )?
        .join()?;
    if !response.IsSuccessStatusCode()? {
        return Err(MediaError::Status(response.StatusCode()?.0.cast_unsigned()));
    }
    let content = response.Content()?;
    let headers = content.Headers()?;
    // A missing length or kind is an error in Windows, but normal on the web.
    let length = headers.ContentLength().and_then(|length| length.Value());
    if length.is_ok_and(|length| length > most) {
        return Err(too_large());
    }
    let kind = headers
        .ContentType()
        .and_then(|kind| kind.MediaType())
        .map(|kind| kind.to_string_lossy())
        .unwrap_or_default();
    let stream = content.ReadAsInputStreamAsync()?.join()?;
    let mut bytes = Vec::new();
    loop {
        let piece = stream
            .ReadAsync(&Buffer::Create(PIECE)?, PIECE, InputStreamOptions::Partial)?
            .join()?;
        let length = piece.Length()? as usize;
        if length == 0 {
            break;
        }
        let start = bytes.len();
        bytes.resize(start + length, 0);
        DataReader::FromBuffer(&piece)?.ReadBytes(&mut bytes[start..])?;
        if bytes.len() as u64 > most {
            return Err(too_large());
        }
    }
    let url = response
        .RequestMessage()
        .and_then(|request| request.RequestUri())
        .and_then(|uri| uri.AbsoluteUri())
        .map_or_else(|_| url.to_owned(), |url| url.to_string_lossy());
    Ok(Fetched { bytes, kind, url })
}

#[cfg(not(windows))]
pub fn fetch(_url: &str, _most: u64) -> Result<Fetched> {
    Err(crate::MediaError::NotSupported)
}

#[cfg(not(windows))]
pub fn fetch_private(_url: &str, _most: u64) -> Result<Fetched> {
    Err(crate::MediaError::NotSupported)
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use std::io::{Read as _, Write as _};

    use super::*;
    use crate::MediaError;

    /// Answers one request on this computer.
    fn server(answer: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            stream.write_all(answer.as_bytes()).unwrap();
        });
        format!("http://{address}/a")
    }

    #[test]
    fn a_page_is_downloaded_with_its_kind() {
        let url = server(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
        );
        let fetched = fetch(&url, 1000).unwrap();
        assert_eq!(fetched.bytes, b"hello");
        assert_eq!(fetched.kind, "text/html");
        assert_eq!(fetched.url, url);
    }

    /// A calendar must not come from a copy that Windows kept.
    #[test]
    fn private_things_are_downloaded_again_each_time() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for text in ["one", "two"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request).unwrap();
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/calendar\r\nCache-Control: max-age=9999\r\nContent-Length: 3\r\nConnection: close\r\n\r\n{text}"
                );
                stream.write_all(answer.as_bytes()).unwrap();
            }
        });
        assert_eq!(fetch_private(&url, 1000).unwrap().bytes, b"one");
        assert_eq!(fetch_private(&url, 1000).unwrap().bytes, b"two");
    }

    #[test]
    fn errors_and_large_files_are_refused() {
        let missing =
            server("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        assert!(matches!(
            fetch(&missing, 1000),
            Err(MediaError::Status(404))
        ));
        let large =
            server("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
        assert!(matches!(fetch(&large, 4), Err(MediaError::TooLarge(_))));
        assert!(fetch("not an address", 1000).is_err());
    }
}
