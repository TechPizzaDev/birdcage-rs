// Copyright (C) 2025, Cloudflare, Inc.
// All rights reserved.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are
// met:
//
//     * Redistributions of source code must retain the above copyright notice,
//       this list of conditions and the following disclaimer.
//
//     * Redistributions in binary form must reproduce the above copyright
//       notice, this list of conditions and the following disclaimer in the
//       documentation and/or other materials provided with the distribution.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
// IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO,
// THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
// PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR
// CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
// EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
// PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
// PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
// LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
// NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
// SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use crate::body::ExampleBody;
use futures_util::{Future, SinkExt};
use http::{Request, Response};
use quiche::h3::{Header, NameValue};
use std::sync::Arc;
use tokio_quiche::http3::driver::{
    H3ConnectionError, H3Event, IncomingH3Headers, OutboundFrame, OutboundFrameSender,
    RawPriorityValue, ServerEventStream, ServerH3Event,
};
use tracing::{error, info, warn};

/// A simple [service function].
///
/// If the request's path follows the form `/stream-bytes/<num_bytes>`, the
/// response will come with a body that is `num_bytes` long.
///
/// For example, `https://test.com/stream-bytes/57` will return a 200 response with a body that is
/// 57 bytes long.
///
/// [service function]: https://docs.rs/hyper/latest/hyper/service/index.html
pub async fn service_fn<T>(request: Request<T>) -> anyhow::Result<Response<ExampleBody>> {
    let body = ExampleBody::new(&request);
    Ok(Response::builder().status(200).body(body)?)
}

/// A basic asynchronous HTTP/3 server served by tokio-quiche.
///
/// Note that this is simply an example, and **should not be run in
/// production**. This merely shows how one could use tokio-quiche to write an
/// HTTP/3 server.
pub struct Server<S, R>
where
    S: Fn(Request<()>) -> R + Send + Sync + 'static,
{
    service_fn: Arc<S>,
}

impl<S, R> Server<S, R>
where
    S: Fn(Request<()>) -> R + Send + Sync + 'static,
    R: Future<Output = Response<ExampleBody>> + Send + 'static,
{
    /// Create the server by registering a [service function].
    ///
    /// [service function]: https://docs.rs/hyper/latest/hyper/service/index.html
    pub fn new(service_fn: S) -> Self {
        Server {
            service_fn: Arc::new(service_fn),
        }
    }

    /// Serve the connection.
    ///
    /// The [`Server`] will listen for [`ServerH3Event`]s, process them, and
    /// send response data back to tokio-quiche for quiche-side processing
    /// and flushing.
    ///
    /// tokio-quiche's `H3Driver` emits these events in response to data that
    /// comes off the underlying socket.
    pub async fn serve_connection(
        &mut self,
        h3_event_receiver: &mut ServerEventStream,
    ) -> Result<(), H3ConnectionError> {
        loop {
            match h3_event_receiver.recv().await {
                Some(event) => self.handle_server_h3_event(event).await?,
                None => {
                    // The sender was dropped, implying connection was terminated
                    return Ok(());
                }
            }
        }
    }

    /// Handle a [`H3Event`].
    ///
    /// For simplicity's sake, we only handle a couple of events here.
    fn handle_h3_event(event: H3Event) -> Result<(), H3ConnectionError> {
        match event {
            // Received an explicit connection level error. Not much to do here.
            H3Event::ConnectionError(err) => Err(err.into()),

            // The connection has shutdown.
            H3Event::ConnectionShutdown(err) => Err(match err {
                Some(err) => err,
                None => quiche::h3::Error::Done.into(),
            }),

            _ => {
                error!("received unhandled event: {event:?}");
                Ok(())
            }
        }
    }

    /// Handle a [`ServerH3Event`].
    ///
    /// TODO(evanrittenhouse): support POST requests
    async fn handle_server_h3_event(
        &mut self,
        event: ServerH3Event,
    ) -> Result<(), H3ConnectionError> {
        match event {
            ServerH3Event::Core(event) => Self::handle_h3_event(event),

            ServerH3Event::Headers {
                incoming_headers,
                priority,
                is_in_early_data: _,
            } => {
                // Received headers for a new stream from the H3Driver.
                self.handle_incoming_headers(incoming_headers, priority)
                    .await;
                Ok(())
            }
        }
    }

    /// Respond to the request corresponding to the [`IncomingH3Headers`].
    ///
    /// This function transforms the incoming headers into a [`Request`],
    /// creating the proper response body if requested. It then spawns a
    /// Tokio task which calls the `service_fn` on the [`Request`].
    async fn handle_incoming_headers(
        &mut self,
        headers: IncomingH3Headers,
        _priority: Option<RawPriorityValue>,
    ) {
        info!("received headers: {:?}", &headers);

        let IncomingH3Headers {
            headers: list,
            send: mut frame_sender,
            ..
        } = headers;

        let req = match convert_headers(list) {
            Ok((uri, req)) => {
                let uri = uri.build().expect("can't build uri");
                req.uri(uri).body(()).expect("can't build request")
            }
            Err(err) => {
                Self::end_stream(&mut frame_sender).await;
                return;
            }
        };

        let service_fn = Arc::clone(&self.service_fn);

        // TODO: use the _priority input parameter in request handling
        tokio::spawn(async move {
            Self::handle_request(service_fn, req, frame_sender).await;
        });
    }

    /// Get a [`Response`] for a [`Request`] by calling the `service_fn`.
    ///
    /// The `frame_sender` parameter connects back to tokio-quiche `H3Driver`,
    /// which communicates the data back to quiche.
    async fn handle_request(
        service_fn: Arc<S>,
        req: Request<()>,
        mut frame_sender: OutboundFrameSender,
    ) {
        let res = service_fn(req).await;

        // Convert the result of the `service_fn` into headers and a body which
        // can be transmitted to tokio-quiche.
        let (h3_headers, body) = convert_response(res);

        let _ = frame_sender
            .send(OutboundFrame::Headers(h3_headers, None))
            .await;

        body.send(frame_sender).await;
    }

    /// End the stream.
    ///
    /// This will send  STOP_SENDING and RESET_STREAM frames to the client.
    async fn end_stream(frame_sender: &mut OutboundFrameSender) {
        let _ = frame_sender.send(OutboundFrame::PeerStreamError).await;
    }
}

#[derive(thiserror::Error, Debug)]
#[error(transparent)]
enum InvalidHeader {
    Name(#[from] http::header::InvalidHeaderName),
    Value(#[from] http::header::InvalidHeaderValue),
    Path(#[from] http::uri::InvalidUri),
}

/// Convert a list of [Header]s into a request object which can be processed by
/// the [`Server`].
///
/// This serves as an example, and does not ensure HTTP semantics by any means.
/// For example, this will not ensure that required pseudo-headers are present,
/// nor will it detect duplicate pseudo-headers.
fn convert_headers(
    headers: Vec<Header>,
) -> Result<(http::uri::Builder, http::request::Builder), InvalidHeader> {
    let mut req = Request::builder();
    let mut uri = http::Uri::builder();

    for header in headers {
        let name = header.name();
        let value = header.value();

        let Some(first) = name.first().and_then(|&f| std::char::from_u32(f as u32)) else {
            warn!("received header with no or invalid first character");
            continue;
        };

        if first == ':' {
            match name {
                b":method" => {
                    req = req.method(value);
                }
                b":scheme" => {
                    uri = uri.scheme(value);
                }
                b":authority" => {
                    let host = http::HeaderValue::from_bytes(value)?;
                    uri = uri.authority(host.as_bytes());
                    req.headers_mut().map(|h| h.insert("host", host));
                }
                b":path" => {
                    let path = http::uri::PathAndQuery::try_from(value)?;
                    uri = uri.path_and_query(path);
                }
                _ => {
                    warn!("received unknown pseudo-header: {name:?}");
                }
            }
        } else if let Some(h) = req.headers_mut() {
            h.insert(
                http::HeaderName::from_bytes(name)?,
                http::HeaderValue::from_bytes(value)?,
            );
        }
    }

    Ok((uri, req))
}

/// Convert a [`Response`] into headers and a body, readable by tokio-quiche.
fn convert_response<B>(res: Response<B>) -> (Vec<Header>, B) {
    let mut h3_headers = Vec::with_capacity(1 + res.headers().len());
    h3_headers.push(Header::new(b":status", res.status().as_str().as_bytes()));

    for (name, value) in res.headers().iter() {
        h3_headers.push(Header::new(name.as_ref(), value.as_bytes()));
    }

    (h3_headers, res.into_body())
}
