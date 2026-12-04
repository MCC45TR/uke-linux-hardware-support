// SPDX-License-Identifier: MIT

use crate::media_signals::Signals;
use ashpd::desktop::screencast::{
    OpenPipeWireRemoteOptions, Screencast, SelectSourcesOptions, SourceType, StartCastOptions,
};
use ashpd::desktop::{CreateSessionOptions, PersistMode, Session};
use futures_util::StreamExt;
use gstreamer as gst;
use gst::prelude::*;
use std::future::Future;
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::time::Duration;
use tokio::io::unix::AsyncFd;

const METHOD_TIMEOUT: Duration = Duration::from_secs(6);
const CONSENT_TIMEOUT: Duration = Duration::from_secs(60);

async fn request<T, E: std::fmt::Display>(
    signal: &AsyncFd<BorrowedFd<'_>>,
    stopped: &Signals,
    duration: Duration,
    outcome: impl Future<Output = Result<T, E>>,
) -> Result<T, String> {
    tokio::select! {
        biased;
        ready = signal.readable() => {
            let mut ready = ready.map_err(|_| "Cannot observe screen capture interruption")?;
            stopped.requested();
            ready.clear_ready();
            Err("Screen capture was interrupted".into())
        }
        accepted = tokio::time::timeout(duration, outcome) => {
            accepted.map_err(|_| "Screen capture portal timed out")?
                .map_err(|error| format!("Screen capture portal: {error}"))
        }
    }
}

pub(crate) struct ScreenSession {
    session: Session<Screencast>,
    remote: OwnedFd,
    node: u32,
}

impl ScreenSession {
    pub async fn open(signal: &AsyncFd<BorrowedFd<'_>>, stopped: &Signals) -> Result<Self, String> {
        let portal = request(signal, stopped, METHOD_TIMEOUT, Screencast::new()).await?;
        let session = request(
            signal,
            stopped,
            METHOD_TIMEOUT,
            portal.create_session(CreateSessionOptions::default()),
        ).await?;
        let outcome = async {
            let options = SelectSourcesOptions::default()
                .set_sources(SourceType::MONITOR | SourceType::WINDOW)
                .set_multiple(false)
                .set_persist_mode(PersistMode::DoNot);
            request(signal, stopped, CONSENT_TIMEOUT, portal.select_sources(&session, options)).await?
                .response()
                .map_err(|error| error.to_string())?;
            let streams = request(
                signal,
                stopped,
                CONSENT_TIMEOUT,
                portal.start(&session, None, StartCastOptions::default()),
            ).await?.response().map_err(|error| error.to_string())?;
            let [stream] = streams.streams() else {
                return Err("Select exactly one PipeWire stream".into());
            };
            let node = stream.pipe_wire_node_id();
            if node == 0 || node == u32::MAX {
                return Err("The portal did not return a valid PipeWire stream".into());
            }
            let remote = request(
                signal,
                stopped,
                METHOD_TIMEOUT,
                portal.open_pipe_wire_remote(&session, OpenPipeWireRemoteOptions::default()),
            ).await?;
            Ok((remote, node))
        }.await;
        match outcome {
            Ok((remote, node)) => Ok(Self { session, remote, node }),
            Err(error) => {
                let _ = tokio::time::timeout(METHOD_TIMEOUT, session.close()).await;
                Err(error)
            }
        }
    }

    pub fn bind(&self, source: &gst::Element) {
        source.set_property("fd", self.remote.as_raw_fd());
        // The portal returns a node ID. The target-object property takes a serial/name.
        source.set_property("path", self.node.to_string());
    }

    pub async fn watch_closed(&self, signal: &AsyncFd<BorrowedFd<'_>>, stopped: &Signals)
        -> Result<impl Future<Output = ()> + '_, String>
    {
        let closed = request(signal, stopped, METHOD_TIMEOUT, self.session.receive_closed()).await?;
        Ok(async move {
            tokio::pin!(closed);
            let _ = closed.next().await;
        })
    }

    pub async fn close(self) {
        let _ = tokio::time::timeout(METHOD_TIMEOUT, self.session.close()).await;
    }
}
