// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Network play (task 86, `app/docs/network.md`): the protocol both ends speak, the game
//! server (one match per process: lobby, one-time keys, seat tokens, a leader stepping at the
//! match speed and relaying every tick's journal), and the client side (a connection, a
//! follower that applies the journals, and a headless client that `rom client` and the tests
//! run).
//!
//! The server's clock only decides when the leader steps; nothing about time or randomness
//! reaches the simulation. Keys and tokens come from the operating system's randomness,
//! outside the match. People change the world only through orders the leader submits
//! (`app/docs/network.md`, rules 1 and 3).

pub mod adviser;
pub mod bench;
pub mod client;
pub mod keys;
pub mod listing;
pub mod protocol;
pub mod report;
pub mod server;
pub mod state;
mod transport;
pub mod url;

pub use adviser::{AwayAdvisers, AwaySeat};
pub use client::{
    ClientOptions, ClientReport, Connection, Credential, Follower, Incoming, Welcome, hello,
    hello_picking, run_client,
};
pub use listing::{PublicServer, fetch_public_servers};
pub use protocol::{
    AwayAdviser, Channel, ClientMessage, FreeSeat, HASH_EVERY, Lobby, MapSpec, MatchSetup,
    PROTOCOL, RefuseReason, SeatInfo, SeatKind, SeatState, ServerMessage, VERSION, WireCommand,
    WireEntry,
};
pub use server::{
    AdminConfig, AdminSecret, Admission, DisconnectPolicy, JoinPassword, Limits, Log, MatchPlan,
    Operator, SEAT_FREE_AFTER, Server, ServerConfig, ServerHandle, ServerPerf, Status,
};
pub use state::{Ban, KeyCounts, StateDb, Suspension};
pub use url::ServerUrl;

/// Unix seconds as `2026-11-30 21:05:09` (UTC), as the seat lists and the HUD show a time.
pub fn utc_text(at: i64) -> String {
    server::utc_text(at)
}

/// Everything that can go wrong in network play.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    /// A socket or file failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The server's state database failed.
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    /// A server address could not be read.
    #[error("bad server address {0}")]
    Url(String),
    /// The WebSocket failed.
    #[error("websocket: {0}")]
    Ws(String),
    /// TLS failed or is not built in.
    #[error("tls: {0}")]
    Tls(String),
    /// The operating system gave no random bytes.
    #[error("random bytes: {0}")]
    Random(String),
    /// The server refused to admit us.
    #[error("refused: {detail}")]
    Refused {
        /// Why.
        reason: RefuseReason,
        /// In words.
        detail: String,
    },
    /// The other side broke the protocol, or the connection ended.
    #[error("{0}")]
    Protocol(String),
    /// The match could not be built, saved or loaded.
    #[error("{0}")]
    Match(String),
}
