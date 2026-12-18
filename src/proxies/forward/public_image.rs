//! HTTP requests and WebSocket upgrades through an account proxy. Send the checked IP to
//! the proxy while authenticating the origin by its original TLS name.
use super::ForwardProxy;
use axum::{
    body::Bytes,
    http::{HeaderMap, HeaderValue, Method, Request, Uri, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use http_body_util::Full;
use hyper_rustls::{FixedServerNameResolver, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{
        Client,
        connect::proxy::{SocksV5, Tunnel},
    },
    rt::TokioExecutor,
};
use reqwest::Url;
use std::net::SocketAddr;
use zeroize::Zeroizing;

pub(super) struct PinnedProxy {
    uri: Uri,
    socks: bool,
    auth: Option<Zeroizing<(String, String)>>,
}

impl PinnedProxy {
    pub(super) fn new(url: &Url, user: &str, password: &str) -> Option<Self> {
        let socks = url.scheme().starts_with("socks");
        let scheme = if socks { "http" } else { url.scheme() };
        let host = url.host_str()?;
        let port = url.port_or_known_default()?;
        let uri = format!("{scheme}://{host}:{port}/").parse().ok()?;
        let auth = url
            .password()
            .is_some()
            .then(|| Zeroizing::new((user.to_owned(), password.to_owned())));
        Some(Self { uri, socks, auth })
    }
}

impl ForwardProxy {
    pub(crate) async fn public_image_get(
        &self,
        url: &Url,
        address: SocketAddr,
    ) -> Option<reqwest::Response> {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_static("image/*,*/*;q=0.8"),
        );
        self.pinned_get(url, address, headers).await
    }

    pub(crate) async fn pinned_get(
        &self,
        url: &Url,
        address: SocketAddr,
        headers: HeaderMap,
    ) -> Option<reqwest::Response> {
        self.pinned_proxy.get(url, address, headers).await
    }
    pub(crate) async fn pinned_post(
        &self,
        url: &Url,
        address: SocketAddr,
        headers: HeaderMap,
        body: Bytes,
    ) -> Option<reqwest::Response> {
        self.pinned_proxy
            .request(Method::POST, url, address, headers, body)
            .await
    }
}

impl PinnedProxy {
    async fn get(
        &self,
        url: &Url,
        address: SocketAddr,
        headers: HeaderMap,
    ) -> Option<reqwest::Response> {
        self.request(Method::GET, url, address, headers, Bytes::new())
            .await
    }

    async fn request(
        &self,
        method: Method,
        url: &Url,
        address: SocketAddr,
        mut headers: HeaderMap,
        body: Bytes,
    ) -> Option<reqwest::Response> {
        if !crate::proxies::public_destination(address.ip()) {
            return None;
        }
        let origin: Uri = url.as_str().parse().ok()?;
        let authority = origin.authority()?;
        let host = authority.host().trim_matches(['[', ']']).to_owned();
        let server = rustls::pki_types::ServerName::try_from(host).ok()?;
        let pinned = Uri::builder()
            .scheme(origin.scheme()?.clone())
            .authority(address.to_string())
            .path_and_query(origin.path_and_query()?.clone())
            .build()
            .ok()?;
        headers.insert(
            header::HOST,
            HeaderValue::from_str(authority.as_str()).ok()?,
        );
        let mut req = Request::builder()
            .method(method)
            .uri(pinned)
            .body(Full::new(body))
            .ok()?;
        *req.headers_mut() = headers;
        let tls = || {
            HttpsConnectorBuilder::new()
                .with_provider_and_webpki_roots(rustls::crypto::ring::default_provider())
                .ok()
        };
        let proxy_transport = tls()?.https_or_http().enable_http1().build();
        let origin_tls = tls()?
            .https_or_http()
            .with_server_name_resolver(FixedServerNameResolver::new(server))
            .enable_http1();
        let builder = Client::builder(TokioExecutor::new());
        let proxy = self;
        let response = if proxy.socks {
            let mut tunnel = SocksV5::new(proxy.uri.clone(), proxy_transport);
            if let Some(auth) = &proxy.auth {
                tunnel = tunnel.with_auth(auth.0.clone(), auth.1.clone());
            }
            builder
                .build(origin_tls.wrap_connector(tunnel))
                .request(req)
                .await
                .ok()?
        } else {
            let mut tunnel = Tunnel::new(proxy.uri.clone(), proxy_transport);
            if let Some(auth) = &proxy.auth {
                let value = STANDARD.encode(format!("{}:{}", auth.0, auth.1));
                tunnel = tunnel.with_auth(format!("Basic {value}").parse().ok()?);
            }
            builder
                .build(origin_tls.wrap_connector(tunnel))
                .request(req)
                .await
                .ok()?
        };
        Some(response.map(reqwest::Body::wrap).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[tokio::test]
    async fn http_proxy_receives_checked_ip_and_origin_get_receives_only_image_headers() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "http://fixture:synthetic@{}",
            listener.local_addr().unwrap()
        );
        let proxy =
            PinnedProxy::new(&Url::parse(&endpoint).unwrap(), "fixture", "synthetic").unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(socket);
            for expected in ["CONNECT 203.0.113.11:80 HTTP/1.1", "GET /picture HTTP/1.1"] {
                let mut request = String::new();
                socket.read_line(&mut request).await.unwrap();
                assert_eq!(request.trim_end(), expected);
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    assert!(socket.read_line(&mut line).await.unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    headers.push_str(&line.to_ascii_lowercase());
                }
                if expected.starts_with("CONNECT") {
                    assert!(headers.contains("proxy-authorization: basic "));
                    socket
                        .get_mut()
                        .write_all(b"HTTP/1.1 200 OK\r\n\r\n")
                        .await
                        .unwrap();
                } else {
                    assert!(headers.contains("host: asset.example.test"));
                    assert!(!headers.contains("authorization:"));
                    socket
                        .get_mut()
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nimage")
                        .await
                        .unwrap();
                }
            }
        });
        let url = Url::parse("http://asset.example.test/picture").unwrap();
        assert!(
            proxy
                .get(&url, "127.0.0.1:80".parse().unwrap(), HeaderMap::new())
                .await
                .is_none()
        );
        let resp = proxy
            .get(&url, "203.0.113.11:80".parse().unwrap(), HeaderMap::new())
            .await
            .unwrap();
        assert_eq!(resp.bytes().await.unwrap().as_ref(), b"image");
        server.await.unwrap();
    }
    #[tokio::test]
    async fn upgraded_request_uses_pinned_tunnel_and_original_host() {
        use crate::accounts::ws_handshake;
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::{
            WebSocketStream,
            tungstenite::{Message, handshake::server, protocol::Role},
        };

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let proxy = PinnedProxy::new(&endpoint, "", "").unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(socket);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            assert_eq!(line.trim_end(), "CONNECT 203.0.113.11:80 HTTP/1.1");
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).await.unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
            }
            reader
                .get_mut()
                .write_all(b"HTTP/1.1 200 OK\r\n\r\n")
                .await
                .unwrap();
            #[allow(clippy::result_large_err)]
            let check = |req: &server::Request, res: server::Response| {
                assert_eq!(req.uri(), "/team/v3/responses?tenant=test");
                assert_eq!(req.headers()[header::HOST], "ws.example.test");
                assert_eq!(req.headers()[header::AUTHORIZATION], "Bearer synthetic");
                Ok(res)
            };
            let mut socket = tokio_tungstenite::accept_hdr_async(reader.into_inner(), check)
                .await
                .unwrap();
            assert_eq!(
                socket.next().await.unwrap().unwrap(),
                Message::text("request")
            );
            socket.send(Message::text("reply")).await.unwrap();
        });
        let url = Url::parse("http://ws.example.test/team/v3/responses?tenant=test").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer synthetic"),
        );
        let accept = ws_handshake::offer(&mut headers).unwrap();
        let response = proxy
            .get(&url, "203.0.113.11:80".parse().unwrap(), headers)
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            axum::http::StatusCode::SWITCHING_PROTOCOLS
        );
        assert!(ws_handshake::accepted(response.headers(), &accept));
        let mut ws =
            WebSocketStream::from_raw_socket(response.upgrade().await.unwrap(), Role::Client, None)
                .await;
        ws.send(Message::text("request")).await.unwrap();
        assert_eq!(ws.next().await.unwrap().unwrap(), Message::text("reply"));
        server.await.unwrap();
    }
}
