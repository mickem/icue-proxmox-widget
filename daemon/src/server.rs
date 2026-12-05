//! HTTP on loopback: the snapshot, a live stream of it, and the widget page for a browser.
//! Read-only: nothing here changes a server, and no request can carry a token anywhere.

use crate::poller::Hub;
use axum::{
    Router,
    extract::State,
    http::{HeaderValue, header},
    response::{
        Html, IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::get,
};
use futures_util::stream::{self, Stream, StreamExt};
use std::{convert::Infallible, net::SocketAddr, sync::Arc, time::Duration};
use tokio_stream::wrappers::WatchStream;
use tower_http::cors::{Any, CorsLayer};

const WIDGET_HTML: &str = include_str!("../../widget/index.html");
const WIDGET_ICON: &str = include_str!("../../widget/icon.svg");

fn router(hub: Arc<Hub>) -> Router {
    // GET only. The answers hold no secret, so any origin may read them (the widget's
    // origin inside iCUE is not a web origin we could name).
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any).allow_private_network(true);
    Router::new()
        .route("/", get(|| async { Html(WIDGET_HTML) }))
        .route("/icon.svg", get(|| async { ([(header::CONTENT_TYPE, "image/svg+xml")], WIDGET_ICON) }))
        .route("/status", get(status))
        .route("/stream", get(stream_events))
        .route("/healthz", get(|| async { "ok" }))
        .layer(cors)
        .with_state(hub)
}

async fn status(State(hub): State<Arc<Hub>>) -> Response {
    let mut res = hub.snapshot_json().as_str().to_owned().into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

async fn stream_events(State(hub): State<Arc<Hub>>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = hub.changes.subscribe();
    let h = hub.clone();
    // WatchStream yields the current value first: every client starts with a full snapshot.
    let s = WatchStream::new(rx).map(move |_| Ok(Event::default().data(h.snapshot_json().as_str())));
    // A tick keeps the widget's "last heard" fresh between polls (see STREAM_STALL_MS).
    let ticks = stream::unfold((), |_| async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        Some((Ok(Event::default().event("tick").data("")), ()))
    });
    Sse::new(stream::select(s, ticks)).keep_alive(KeepAlive::default())
}

pub async fn serve(hub: Arc<Hub>, binds: &[SocketAddr]) -> std::io::Result<()> {
    hub.spawn_pollers();
    let router = router(hub);
    let mut tasks = Vec::new();
    for addr in binds {
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| std::io::Error::new(e.kind(), format!("cannot listen on {addr}: {e}")))?;
        eprintln!("pvestatus listening on http://{addr}");
        let r = router.clone();
        tasks.push(tokio::spawn(async move { axum::serve(listener, r).await }));
    }
    for t in tasks {
        t.await.map_err(std::io::Error::other)??;
    }
    Ok(())
}
