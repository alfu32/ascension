// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 262: the clients of `rom bench-net`. A [`Pool`] drops into an open world seat after
//! seat, each seat on its own connection with its own computer player whose orders travel
//! over that connection like a person's. To keep 64 clients on one machine, the seats share
//! one follower world: the first connection's turns step it, every connection receives,
//! counts and acknowledges its own turns, and every connection reports the shared world's
//! hashes, so the server compares them for each.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rom_ai::Brain;
use rom_match::{Entry, Spec};
use rom_sim::{Command, PlayerId, SimError};

use crate::NetError;
use crate::client::{Connection, Credential, Follower, Incoming, hello};
use crate::protocol::{ClientMessage, HASH_EVERY, ServerMessage, WireCommand};

/// How long a join may wait for the server's start and snapshot.
const JOIN_WAIT: Duration = Duration::from_secs(300);

/// One seat of the pool.
struct Seat {
    player: PlayerId,
    conn: Connection,
    brain: Brain,
    /// Orders sent and not yet settled, by sequence number.
    sent: BTreeMap<u64, (Command, u64)>,
    seq: u64,
    orders: u64,
    rejected: u64,
    /// The newest turn this connection received.
    last_turn: u64,
}

/// What one join cost.
#[derive(Clone, Debug, Default)]
pub struct Joined {
    /// The seat taken.
    pub seat: u32,
    /// The leader's tick the snapshot stood at (0 without one).
    pub tick: u64,
    /// The snapshot's size as sent, in bytes (0 without one).
    pub snapshot_bytes: u64,
    /// From the first `Hello` to the whole snapshot received.
    pub took: Duration,
    /// The snapshot, when asked to keep it.
    pub snapshot: Option<Vec<u8>>,
}

/// Totals over every seat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    /// Payload bytes received by every connection together.
    pub received: u64,
    /// Payload bytes sent by every connection together.
    pub sent: u64,
    /// Orders sent.
    pub orders: u64,
    /// Orders the leader refused.
    pub rejected: u64,
}

/// Seats sharing one follower world (see the module's notes).
pub struct Pool {
    url: String,
    bot: Spec,
    snapshot_dir: PathBuf,
    seats: Vec<Seat>,
    follower: Option<Follower>,
    seed: u64,
    /// A turn did not apply: turns are ignored until the snapshot comes.
    lost: bool,
    /// Turns that did not apply.
    pub desyncs: u32,
    threads: usize,
}

impl Pool {
    /// A pool for the open server at `url`; every seat's computer player plays `bot`.
    pub fn new(url: &str, bot: Spec, snapshot_dir: PathBuf) -> Self {
        Self {
            url: url.into(),
            bot,
            snapshot_dir,
            seats: Vec::new(),
            follower: None,
            seed: 0,
            lost: false,
            desyncs: 0,
            threads: std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 8)),
        }
    }

    /// Seats joined.
    pub fn len(&self) -> usize {
        self.seats.len()
    }

    /// Whether no seat has joined.
    pub fn is_empty(&self) -> bool {
        self.seats.is_empty()
    }

    /// The shared world's tick.
    pub fn tick(&self) -> u64 {
        self.follower
            .as_ref()
            .map_or(0, |f| f.core().world().tick())
    }

    /// The shared follower.
    pub fn follower(&self) -> Option<&Follower> {
        self.follower.as_ref()
    }

    /// The oldest newest turn any connection has received.
    pub fn slowest_turn(&self) -> u64 {
        self.seats.iter().map(|s| s.last_turn).min().unwrap_or(0)
    }

    /// Payload bytes each connection has received, in seat order.
    pub fn received_by_seat(&self) -> Vec<u64> {
        self.seats.iter().map(|s| s.conn.received_bytes()).collect()
    }

    /// Totals over every seat.
    pub fn traffic(&self) -> Traffic {
        self.seats.iter().fold(Traffic::default(), |t, s| Traffic {
            received: t.received + s.conn.received_bytes(),
            sent: t.sent + s.conn.sent_bytes(),
            orders: t.orders + s.orders,
            rejected: t.rejected + s.rejected,
        })
    }

    /// Takes the first free slot as `name` with no key (an open server); waits for the start
    /// and the snapshot. `keep` keeps the snapshot's bytes in the answer.
    pub fn join(&mut self, name: &str, keep: bool) -> Result<Joined, NetError> {
        let began = Instant::now();
        let (conn, welcome) = hello(&self.url, &Credential::Open, name)?;
        let player = PlayerId(welcome.seat + 1);
        let mut joined = Joined {
            seat: welcome.seat,
            ..Joined::default()
        };
        let first = self.follower.is_none();
        let deadline = Instant::now() + JOIN_WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(NetError::Protocol(
                    "no start or snapshot after joining".into(),
                ));
            }
            match conn.recv_timeout(left) {
                Some(Incoming::Message(message)) => match *message {
                    ServerMessage::Start {
                        setup, snapshot, ..
                    } => {
                        if first {
                            self.seed = setup.seed;
                            self.follower = Some(
                                Follower::start(&setup, player, &self.snapshot_dir)
                                    .map_err(NetError::Match)?,
                            );
                        }
                        if !snapshot {
                            break;
                        }
                    }
                    ServerMessage::Ping { nonce } => {
                        conn.send(&ClientMessage::Pong { nonce });
                    }
                    ServerMessage::Bye { reason } => return Err(NetError::Protocol(reason)),
                    _ => {}
                },
                Some(Incoming::Snapshot { tick, save }) => {
                    joined.tick = tick;
                    joined.snapshot_bytes = save.len() as u64;
                    if first && let Some(f) = self.follower.as_mut() {
                        f.load_snapshot(&save).map_err(NetError::Match)?;
                    }
                    if keep {
                        joined.snapshot = Some(save);
                    }
                    break;
                }
                Some(Incoming::Closed(why)) => return Err(NetError::Protocol(why)),
                None => {}
            }
        }
        joined.took = began.elapsed();
        let rules = self
            .follower
            .as_ref()
            .map(|f| Arc::clone(f.rules()))
            .ok_or_else(|| NetError::Protocol("no match".into()))?;
        let brain = Brain::new(
            rules,
            player,
            &self.bot.profile,
            &self.bot.difficulty,
            self.seed,
        )
        .map_err(|e| NetError::Match(format!("computer player: {e}")))?;
        // In strict lockstep the leader waits for this connection from now on.
        conn.send(&ClientMessage::Done { tick: joined.tick });
        self.seats.push(Seat {
            player,
            conn,
            brain,
            sent: BTreeMap::new(),
            seq: 0,
            orders: 0,
            rejected: 0,
            last_turn: joined.tick,
        });
        Ok(joined)
    }

    /// Follows the match until the shared world reaches `tick`, calling `sample` about every
    /// `every`; fails when nothing arrives for `stall`.
    pub fn run_until(
        &mut self,
        tick: u64,
        every: Duration,
        stall: Duration,
        mut sample: impl FnMut(&Self),
    ) -> Result<(), NetError> {
        let mut last_sample = Instant::now();
        let mut last_arrival = Instant::now();
        while self.tick() < tick {
            if self.pump(Duration::from_millis(20))? {
                last_arrival = Instant::now();
            } else if last_arrival.elapsed() > stall {
                return Err(NetError::Protocol(format!(
                    "no turn for {} s at tick {}",
                    stall.as_secs(),
                    self.tick()
                )));
            }
            if last_sample.elapsed() >= every {
                sample(self);
                last_sample = Instant::now();
            }
        }
        Ok(())
    }

    /// Handles what has arrived; true when the shared world stepped.
    fn pump(&mut self, wait: Duration) -> Result<bool, NetError> {
        let mut arrived = None;
        if let Some(incoming) = self.seats.first().and_then(|s| s.conn.recv_timeout(wait)) {
            arrived = self.primary(incoming)?;
        }
        // One tick at a time: the computer players think and acknowledge before the next.
        while arrived.is_none()
            && let Some(incoming) = self.seats.first().and_then(|s| s.conn.try_recv())
        {
            arrived = self.primary(incoming)?;
        }
        for index in 1..self.seats.len() {
            while let Some(incoming) = self.seats[index].conn.try_recv() {
                self.other(index, incoming)?;
            }
        }
        let Some(tick) = arrived else {
            return Ok(false);
        };
        self.think(tick);
        let hash = tick
            .is_multiple_of(HASH_EVERY)
            .then(|| self.follower.as_ref().map(|f| f.core().world().hash()))
            .flatten();
        for seat in &self.seats {
            if let Some(hash) = hash {
                seat.conn.send(&ClientMessage::Hash { tick, hash });
            }
            seat.conn.send(&ClientMessage::Done { tick });
        }
        Ok(true)
    }

    /// The first connection: its turns step the shared world. Returns the tick reached.
    fn primary(&mut self, incoming: Incoming) -> Result<Option<u64>, NetError> {
        match incoming {
            Incoming::Closed(why) => Err(NetError::Protocol(why)),
            Incoming::Snapshot { tick, save } => {
                if let Some(f) = self.follower.as_mut() {
                    f.load_snapshot(&save).map_err(NetError::Match)?;
                }
                self.lost = false;
                Ok(Some(tick))
            }
            Incoming::Message(message) => match *message {
                ServerMessage::Turn { tick, entries } => {
                    self.seats[0].last_turn = tick;
                    let Some(f) = self.follower.as_mut() else {
                        return Ok(None);
                    };
                    if self.lost || tick < f.core().world().tick() {
                        return Ok(None);
                    }
                    let journal = crate::protocol::journal(tick, entries);
                    for seat in &mut self.seats {
                        let ours = journal
                            .entries
                            .iter()
                            .any(|e| matches!(e, Entry::Order(c) if c.player == seat.player));
                        if ours {
                            seat.brain.accepted();
                        }
                    }
                    match f.follow(&journal) {
                        Ok(_) => Ok(Some(f.core().world().tick())),
                        Err(_) => {
                            self.desyncs += 1;
                            self.lost = true;
                            self.seats[0].conn.send(&ClientMessage::NeedSnapshot);
                            Ok(None)
                        }
                    }
                }
                other => {
                    self.message(0, other)?;
                    Ok(None)
                }
            },
        }
    }

    /// Any other connection: its turns are counted, its own messages handled.
    fn other(&mut self, index: usize, incoming: Incoming) -> Result<(), NetError> {
        match incoming {
            Incoming::Closed(why) => Err(NetError::Protocol(why)),
            Incoming::Snapshot { .. } => Ok(()),
            Incoming::Message(message) => match *message {
                ServerMessage::Turn { tick, .. } => {
                    self.seats[index].last_turn = tick;
                    Ok(())
                }
                other => self.message(index, other),
            },
        }
    }

    fn message(&mut self, index: usize, message: ServerMessage) -> Result<(), NetError> {
        let seat = &mut self.seats[index];
        match message {
            ServerMessage::Rejected { seq, .. } => {
                seat.rejected += 1;
                if let Some((command, tick)) = seat.sent.remove(&seq) {
                    seat.brain
                        .rejected(&command, &SimError::InvalidOptions, tick);
                }
            }
            ServerMessage::Ping { nonce } => {
                seat.conn.send(&ClientMessage::Pong { nonce });
            }
            ServerMessage::Bye { reason } => return Err(NetError::Protocol(reason)),
            _ => {}
        }
        Ok(())
    }

    /// Every seat's computer player thinks on the shared world, those due in parallel, and
    /// sends its orders over its own connection.
    fn think(&mut self, tick: u64) {
        let Some(f) = self.follower.as_ref() else {
            return;
        };
        let world = f.core().world();
        let mut due: Vec<&mut Seat> = self
            .seats
            .iter_mut()
            .filter(|s| s.brain.thinks_at(tick))
            .collect();
        if due.is_empty() {
            return;
        }
        let per = due.len().div_ceil(self.threads);
        std::thread::scope(|scope| {
            for chunk in due.chunks_mut(per) {
                scope.spawn(move || {
                    for seat in chunk.iter_mut() {
                        for command in seat.brain.think(world, tick) {
                            seat.seq += 1;
                            seat.conn.send(&ClientMessage::Order {
                                seq: seat.seq,
                                command: WireCommand::from(&command),
                            });
                            seat.sent.insert(seat.seq, (command, tick));
                            seat.orders += 1;
                        }
                        let settled = tick.saturating_sub(1_200);
                        seat.sent.retain(|_, (_, at)| *at >= settled);
                    }
                });
            }
        });
    }

    /// Closes every connection.
    pub fn close(self) {
        for seat in self.seats {
            seat.conn.close();
        }
    }
}
