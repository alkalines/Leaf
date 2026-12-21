//! Serving tonic routes over the hybrid TLS profile with the connection's
//! exporter binding attached to every request.

use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use hyper::body::Incoming;
use hyper::server::conn::http2;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use tokio::net::TcpListener;
use tonic::body::Body;
use tonic::service::Routes;
use tower::Service;

use crate::{ExporterBinding, TransportError, accept, server_exporter};

/// Serve `routes` on `listener` over the hybrid TLS profile.
///
/// Each accepted connection completes the TLS handshake and its
/// [`ExporterBinding`] is inserted into the extensions of every request before
/// the routes see it, so a handler reads the same exporter the connector
/// captured for that connection. A peer that cannot complete the profile
/// handshake is dropped before any request reaches `routes`.
///
/// # Errors
///
/// The accept loop logs transient accept failures and keeps serving, so this
/// future normally never resolves. The [`Result`] is reserved for a fatal
/// listener failure.
pub async fn serve_routes(
    listener: TcpListener,
    tls: Arc<ServerConfig>,
    routes: Routes,
) -> Result<(), TransportError> {
    loop {
        let (tcp, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::warn!(%error, "accepting a node transport connection failed");
                continue;
            }
        };
        let tls = Arc::clone(&tls);
        let routes = routes.clone();
        tokio::spawn(async move {
            let stream = match accept(tcp, tls).await {
                Ok(stream) => stream,
                Err(error) => {
                    tracing::debug!(%error, %peer, "rejected a node transport handshake");
                    return;
                }
            };
            let exporter = match server_exporter(&stream) {
                Ok(exporter) => exporter,
                Err(error) => {
                    tracing::debug!(%error, %peer, "rejected a node transport connection");
                    return;
                }
            };
            let service = TowerToHyperService::new(ExporterRoutes { routes, exporter });
            let builder = http2::Builder::new(TokioExecutor::new());
            if let Err(error) = builder
                .serve_connection(TokioIo::new(stream), service)
                .await
            {
                tracing::debug!(%error, %peer, "a node transport connection closed");
            }
        });
    }
}

/// A cloneable wrapper that stamps one connection's exporter onto each request
/// before delegating to the tonic routes.
#[derive(Clone)]
struct ExporterRoutes {
    routes: Routes,
    exporter: ExporterBinding,
}

impl Service<http::Request<Incoming>> for ExporterRoutes {
    type Response = http::Response<Body>;
    type Error = Infallible;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        <Routes as Service<http::Request<Incoming>>>::poll_ready(&mut self.routes, cx)
    }

    fn call(&mut self, mut request: http::Request<Incoming>) -> Self::Future {
        request.extensions_mut().insert(self.exporter.clone());
        Box::pin(self.routes.call(request))
    }
}
