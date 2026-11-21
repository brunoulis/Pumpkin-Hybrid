//! Serves the generated Filament ZIP on the Minecraft Java port.

use std::{
    fmt::Write,
    fs::File,
    io::{self, Cursor, Read},
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use futures_util::TryStreamExt;
use http_body_util::{BodyExt, Empty, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Frame, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use pumpkin_core::net::java::{
    JavaReadHalf, JavaTcpExtension, JavaTcpRoute, JavaWriteHalf, install_java_tcp_extension,
};
use pumpkin_hybrid_compat::Result;
use sha1::{Digest, Sha1};
use tokio::{io::AsyncReadExt, net::TcpStream, sync::Semaphore, time::timeout};
use tokio_util::io::ReaderStream;

type PackBody = UnsyncBoxBody<Bytes, io::Error>;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);

struct PackDelivery {
    file: PathBuf,
    path: String,
    digest: String,
    size: u64,
    transfers: Semaphore,
}

pub(super) fn install(path: &Path) -> Result<()> {
    let file = path.canonicalize()?;
    let mut reader = File::open(&file)?;
    let size = reader.metadata()?.len();
    let mut digest = Sha1::new();
    let mut buffer = [0; 8192];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    let mut hex = String::with_capacity(40);
    for byte in digest.finalize() {
        write!(hex, "{byte:02x}")?;
    }
    let digest = hex;
    let path = format!("/pumpkin-hybrid/filament/{digest}.zip");
    install_java_tcp_extension(Box::new(PackDelivery {
        file,
        path,
        digest,
        size,
        transfers: Semaphore::new(32),
    }))?;
    Ok(())
}

fn authority(host: &str, port: u16) -> Option<String> {
    if port == 0 {
        return None;
    }
    let bare = host
        .strip_prefix('[')
        .and_then(|ip| ip.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return Some(std::net::SocketAddr::new(ip, port).to_string());
    }
    let dns = host.strip_suffix('.').unwrap_or(host);
    if dns.is_empty()
        || dns.len() > 253
        || !dns.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return None;
    }
    Some(format!("{host}:{port}"))
}

fn empty() -> PackBody {
    Empty::new().map_err(|never| match never {}).boxed_unsync()
}

impl PackDelivery {
    async fn response(
        &self,
        request: Request<Incoming>,
    ) -> std::result::Result<Response<PackBody>, hyper::http::Error> {
        if request.uri().path_and_query().map(|path| path.as_str()) != Some(&self.path) {
            return Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(empty());
        }
        let body = match *request.method() {
            Method::GET => {
                let Ok(file) = tokio::fs::File::open(&self.file).await else {
                    return Response::builder()
                        .status(StatusCode::INTERNAL_SERVER_ERROR)
                        .body(empty());
                };
                StreamBody::new(ReaderStream::new(file).map_ok(Frame::data)).boxed_unsync()
            }
            Method::HEAD => empty(),
            _ => {
                return Response::builder()
                    .status(StatusCode::METHOD_NOT_ALLOWED)
                    .header(header::ALLOW, "GET, HEAD")
                    .body(empty());
            }
        };

        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/zip")
            .header(header::CONTENT_LENGTH, self.size)
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
            .body(body)
    }

    async fn route_stream(
        &'static self,
        mut stream: TcpStream,
    ) -> Option<(JavaReadHalf, JavaWriteHalf)> {
        let mut first = [0];
        if timeout(HANDSHAKE_TIMEOUT, stream.peek(&mut first))
            .await
            .ok()?
            .ok()?
            == 0
        {
            return None;
        }
        if !matches!(first[0], b'G' | b'H') {
            let (read, write) = stream.into_split();
            return Some((Box::new(read), Box::new(write)));
        }

        // G/H may also encode a Minecraft handshake length. Preserve the prefix for both protocols.
        let mut prefix = [0; 2];
        timeout(HANDSHAKE_TIMEOUT, stream.read_exact(&mut prefix))
            .await
            .ok()?
            .ok()?;
        let (read, write) = stream.into_split();
        let read = AsyncReadExt::chain(Cursor::new(prefix), read);
        if !matches!(&prefix, b"GE" | b"HE") {
            return Some((Box::new(read), Box::new(write)));
        }
        let _permit = self.transfers.try_acquire().ok()?;
        let io = TokioIo::new(tokio::io::join(read, write));
        let service = service_fn(|request| self.response(request));
        let mut http = http1::Builder::new();
        http.keep_alive(false)
            .timer(TokioTimer::new())
            .header_read_timeout(HEADER_TIMEOUT);
        let _ = timeout(TRANSFER_TIMEOUT, http.serve_connection(io, service)).await;
        None
    }
}

impl JavaTcpExtension for PackDelivery {
    fn route(&'static self, stream: TcpStream) -> JavaTcpRoute {
        Box::pin(self.route_stream(stream))
    }

    fn pack_url(&self, host: &str, port: u16) -> Option<(String, &str)> {
        Some((
            format!("http://{}{}", authority(host, port)?, self.path),
            &self.digest,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::authority;

    #[test]
    fn pack_urls_accept_game_endpoints() {
        assert_eq!(
            authority("play.example.net", 25565).as_deref(),
            Some("play.example.net:25565")
        );
        assert_eq!(authority("::1", 25565).as_deref(), Some("[::1]:25565"));
        assert_eq!(authority("[::1]", 25565).as_deref(), Some("[::1]:25565"));
        assert_eq!(
            authority("127.0.0.1", 25565).as_deref(),
            Some("127.0.0.1:25565")
        );
        for invalid in [
            "",
            "example.net/path",
            "other@example.net",
            "a\0proxy",
            "example.net:80",
        ] {
            assert_eq!(authority(invalid, 25565), None);
        }
        assert_eq!(authority("localhost", 0), None);
    }
}
