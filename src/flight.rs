//! One scan, many listeners. Replay the already-emitted frames in order for
//! late joiners. A disconnected or slow reader never blocks a Rayon worker.
use crate::{cache::Key, service::Sender};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};

type Stream = Arc<Mutex<Job>>;
const MAX_FRAMES: usize = 512;
const MAX_REPLAY_BYTES: usize = 8 * 1024 * 1024;
// Do not hold a permit forever if the HTTP body stops draining. This
// timeout only applies while the two-slot outgoing channel is full.
async fn deliver(tx: &Sender, line: String) -> bool {
    matches!(
        tokio::time::timeout(std::time::Duration::from_secs(10), tx.send(Ok(line))).await,
        Ok(Ok(()))
    )
}

pub(crate) struct Job {
    // An abandoned scan may still be waiting in the CPU queue. Its HTTP
    // permits are already free, but keep it charged until the worker exits.
    _worker: OwnedSemaphorePermit,
    history: Vec<Arc<str>>,
    bytes: usize,
    readers: Vec<mpsc::Sender<Arc<str>>>,
}

impl Job {
    fn active(&self) -> bool {
        self.readers.iter().any(|tx| !tx.is_closed())
    }
}

// Weak entries cannot keep scans alive. Prune on each admission so even a
// never-repeated sequence of queries uses at most capacity + 1 map entries.
pub struct Flights {
    jobs: Mutex<BTreeMap<Key, Weak<Mutex<Job>>>>,
    workers: Arc<Semaphore>,
}

#[derive(Clone)]
pub enum Output {
    Direct(Sender),
    Shared(Stream),
}
impl Output {
    pub fn closed(&self) -> bool {
        match self {
            Self::Shared(job) => !job.lock().unwrap().active(),
            Self::Direct(tx) => tx.is_closed(),
        }
    }
    pub async fn send(&self, line: String) -> bool {
        let mut job = match self {
            Self::Direct(tx) => return deliver(tx, line).await,
            Self::Shared(job) => job.lock().unwrap(),
        };
        if job.history.len() >= MAX_FRAMES || line.len() > MAX_REPLAY_BYTES - job.bytes {
            return false;
        }
        job.bytes += line.len();
        let frame = Arc::<str>::from(line);
        job.readers.retain(|tx| tx.try_send(frame.clone()).is_ok());
        job.history.push(frame);
        !job.readers.is_empty()
    }
}

impl Flights {
    pub fn new(capacity: usize) -> Self {
        Self {
            jobs: Mutex::new(BTreeMap::new()),
            workers: Arc::new(Semaphore::new(capacity)),
        }
    }
    /// Returns a producer for the first subscriber, None for followers.
    /// Each HTTP client still holds one capacity slot. The upstream service
    /// enforces a maximum of 200 hits and a maximum of 30 seconds per scan.
    pub fn subscribe(
        &self,
        key: Key,
        tx: Sender,
        permit: OwnedSemaphorePermit,
    ) -> Result<Option<Output>, ()> {
        // 30s / 120ms + 200 hits + opening, error and closing frames < 512.
        let (forward, mut lines) = mpsc::channel::<Arc<str>>(MAX_FRAMES);
        let mut jobs = self.jobs.lock().unwrap();
        jobs.retain(|_, entry| entry.strong_count() > 0);
        let live = jobs.get(&key).and_then(Weak::upgrade).filter(|j| {
            let mut state = j.lock().unwrap();
            state.readers.retain(|tx| !tx.is_closed());
            if state.readers.is_empty() {
                return false;
            }
            for frame in &state.history {
                let _ = forward.try_send(frame.clone());
            }
            state.readers.push(forward.clone());
            true
        });
        let leader = live.is_none();
        let job = if let Some(live) = live {
            live
        } else {
            let worker = self.workers.clone().try_acquire_owned().map_err(|_| ())?;
            let job = Arc::new(Mutex::new(Job {
                _worker: worker,
                history: Vec::new(),
                bytes: 0,
                readers: vec![forward],
            }));
            jobs.insert(key, Arc::downgrade(&job));
            job
        };
        drop(jobs);
        // Only shared frame references enter this queue. Per socket there
        // are still at most two buffered strings before HTTP backpressure.
        tokio::spawn(async move {
            let _permit = permit;
            loop {
                tokio::select! {
                    _=tx.closed()=>break,
                    next=lines.recv()=>{
                        let Some(line)=next else {break};
                        if !deliver(&tx,line.to_string()).await{break;}
                    }
                }
            }
        });
        Ok(leader.then_some(Output::Shared(job)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn queued_cancelled_work_cannot_accumulate() {
        let flights = Flights::new(1);
        let slots = Arc::new(Semaphore::new(1));
        let permit = || slots.clone().try_acquire_owned().unwrap();
        let (tx, rx) = mpsc::channel(1);
        let queued = flights.subscribe([4; 32], tx, permit()).unwrap().unwrap();
        assert!(!queued.send(".".repeat(MAX_REPLAY_BYTES + 1)).await);
        drop(rx);
        tokio::task::yield_now().await;
        let (new, _rx) = mpsc::channel(1);
        assert!(flights.subscribe([8; 32], new.clone(), permit()).is_err());
        drop(queued);
        assert!(flights.subscribe([8; 32], new, permit()).unwrap().is_some());
    }
    #[tokio::test]
    async fn slow_reader_never_stalls_followers_or_overflows_history() {
        let flights = Flights::new(2);
        let slots = Arc::new(Semaphore::new(2));
        let permit = || slots.clone().try_acquire_owned().unwrap();
        let (tx, rx) = mpsc::channel(1);
        let output = flights.subscribe([7; 32], tx, permit()).unwrap().unwrap();
        let (subscriber, mut healthy) = mpsc::channel(1);
        assert!(
            flights
                .subscribe([7; 32], subscriber, permit())
                .unwrap()
                .is_none()
        );
        for i in 0..MAX_FRAMES {
            let frame = i.to_string();
            assert!(output.send(frame.clone()).await);
            assert_eq!(healthy.recv().await.unwrap().unwrap(), frame);
        }
        assert!(!output.send("too many".into()).await);
        drop(rx);
        drop(healthy);
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while slots.available_permits() != 2 || !output.closed() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(output.closed());
    }
}
