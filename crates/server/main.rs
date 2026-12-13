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

mod args;

use crate::args::Args;

mod body;

mod server;
use crate::server::{Server, service_fn};

use boring::error::ErrorStack;
use boring::ssl::{SslAcceptor, SslFiletype, SslMethod};
use clap::Parser;
use futures::stream::StreamExt;
use http::Request;
use tokio::net::{TcpListener, UdpSocket};
use tokio_quiche::{
    ConnectionParams, ServerH3Driver,
    http3::settings::Http3Settings,
    metrics::DefaultMetrics,
    settings::{CertificateKind, Hooks, QuicSettings, TlsCertificatePaths},
};
use tracing::{error, info, warn};

#[tokio::main]
async fn main() {
    use tracing_subscriber::{fmt::format::FmtSpan, layer::SubscriberExt, util::SubscriberInitExt};

    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_span_events(FmtSpan::CLOSE))
        .with(tracing_subscriber::filter::EnvFilter::from_default_env())
        .init();

    // Create listening socket. Note that we use `ConnectionParams::new_server()`
    // to denote that we're creating a server.
    let args = Args::parse();

    let tcp_listener = TcpListener::bind(&args.address)
        .await
        .expect("TCP socket should be bindable");

    let udp_socket = UdpSocket::bind(&args.address)
        .await
        .expect("UDP socket should be bindable");

    info!("listening on {}", args.address);

    tokio::join!(
        spawn_http2(&args, tcp_listener),
        spawn_http3(&args, udp_socket)
    );
}

fn setup_tls_acceptor(cert_path: &str, key_path: &str) -> Result<SslAcceptor, ErrorStack> {
    let mut tls = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls())?;
    tls.set_session_id_context(b"test")?;
    tls.set_alpn_protos(b"\x02h2\x08http/1.1")?;
    tls.set_private_key_file(key_path, SslFiletype::PEM)?;
    tls.set_certificate_chain_file(cert_path).unwrap();
    Ok(tls.build())
}

async fn spawn_http2(args: &Args, listener: TcpListener) {
    let tls_acceptor = setup_tls_acceptor(&args.tls_cert_path, &args.tls_private_key_path).unwrap();

    loop {
        // Wait for new tcp connection
        let (stream, addr) = listener.accept().await.unwrap();

        let tls_acceptor = tls_acceptor.clone();

        tokio::spawn(async move {
            // Wait for tls handshake to happen
            let stream = match tokio_boring::accept(&tls_acceptor, stream).await {
                Ok(stream) => {
                    // Hyper has its own `AsyncRead` and `AsyncWrite` traits and doesn't use tokio.
                    // `TokioIo` converts between them.
                    hyper_util::rt::TokioIo::new(stream)
                }
                Err(err) => {
                    error!("error during tls handshake connection from {addr}: {err}");
                    return;
                }
            };

            // Hyper also has its own `Service` trait and doesn't use tower. We can use
            // `hyper::service::service_fn` to create a hyper `Service` that calls our app through
            // `tower::Service::call`.

            //let hyper_service = hyper::service::service_fn(move |request: Request<hyper::body::Incoming>| {
            //    // We have to clone `tower_service` because hyper's `Service` uses `&self` whereas
            //    // tower's `Service` requires `&mut self`.
            //    //
            //    // We don't need to call `poll_ready` since `Router` is always ready.
            //    tower_service.clone().call(request)
            //});

            let hyper_service =
                hyper::service::service_fn(move |request: Request<hyper::body::Incoming>| {
                    service_fn(request)
                });

            if let Err(err) =
                hyper_util::server::conn::auto::Builder::new(hyper_util::rt::TokioExecutor::new())
                    .serve_connection_with_upgrades(stream, hyper_service)
                    .await
            {
                warn!("error serving connection from {addr}: {err}");
            }
        });
    }

    /*
    loop {
        // When an incoming TCP connection is received grab a TCP stream for
        // client-server communication.
        //
        // Note, this is a .await point, this loop will loop forever but is not a busy loop. The
        // .await point allows the Tokio runtime to pull the task off of the thread until the task
        // has work to do. In this case, a connection arrives on the port we are listening on and
        // the task is woken up, at which point the task is then put back on a thread, and is
        // driven forward by the runtime, eventually yielding a TCP stream.
        let (stream, _) = listener.accept().await?;
        // Use an adapter to access something implementing `tokio::io` traits as if they implement
        // `hyper::rt` IO traits.
        let io = TokioIo::new(stream);

        // Spin up a new task in Tokio so we can continue to listen for new TCP connection on the
        // current task without waiting for the processing of the HTTP/2 connection we just received
        // to finish
        tokio::task::spawn(async move {
            // Handle the connection from the client using HTTP/2 with an executor and pass any
            // HTTP requests received on that connection to the `hello` function
            if let Err(err) = hyper::server::conn::http2::Builder::new(TokioExecutor)
                .serve_connection(io, service_fn)
                .await
            {
                eprintln!("Error serving connection: {}", err);
            }
        });
    }*/
}

async fn spawn_http3(args: &Args, socket: UdpSocket) {
    let mut quic_settings = QuicSettings::default();
    quic_settings.qlog_dir = std::env::var("QLOGDIR").ok();
    quic_settings.cc_algorithm = args.cc_algorithm.clone();
    quic_settings.initial_congestion_window_packets = args.initial_cwnd_packets;
    quic_settings.enable_hystart = !args.disable_hystart;
    quic_settings.enable_pacing = args.enable_pacing;
    quic_settings.max_pacing_rate = (args.max_pacing_rate > 0).then_some(args.max_pacing_rate);

    let mut listeners = tokio_quiche::listen(
        [socket],
        ConnectionParams::new_server(
            quic_settings,
            TlsCertificatePaths {
                cert: &args.tls_cert_path,
                private_key: &args.tls_private_key_path,
                kind: CertificateKind::X509,
            },
            Hooks::default(),
        ),
        DefaultMetrics,
    )
    .expect("should be able to create a listener from a UDP socket");

    // Pull connections off the socket and serve them.
    let accepted_connection_stream = &mut listeners[0];
    while let Some(conn_res) = accepted_connection_stream.next().await {
        match conn_res {
            Ok(conn) => {
                info!("received new connection!");

                // Create an `H3Driver` to serve the connection.
                let (driver, mut controller) = ServerH3Driver::new(Http3Settings::default());

                // Start the driver. This will execute the handshake under the
                // hood, which lets us start receiving
                // ServerH3Events without needing to do
                // anything extra after this future resolves.
                conn.start(driver);

                // Spawn a task to process the new connection.
                tokio::spawn(async move {
                    let mut server =
                        Server::new(async move |request| service_fn(request).await.unwrap());

                    // tokio-quiche will send events to the `H3Controller`'s
                    // receiver for processing.
                    let _result = server
                        .serve_connection(controller.event_receiver_mut())
                        .await;
                });
            }
            Err(err) => {
                error!("could not create connection: {err:?}");
            }
        }
    }
}
