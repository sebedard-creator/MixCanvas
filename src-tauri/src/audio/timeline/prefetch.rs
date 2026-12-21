//! A small look-ahead for the Rodio queue only. No disk work under a lock.
//! A single worker serves successive playback plans. Each source owns its
//! return queue; cancelled plans cannot deliver a decoder into a new mix.
use super::{PcmWindow, PlacedClip, TIMELINE_LANE_COUNT, TimelineMixSource, WSOLA_HOP_FRAMES};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc::{Receiver, SyncSender, sync_channel},
};

const LIMIT: usize = TIMELINE_LANE_COUNT * 2;
const TICK: usize = 128;

struct Request {
    index: usize,
    path: Arc<str>,
    start_seconds: f64,
    generation: usize,
    current: Arc<AtomicUsize>,
    reply: SyncSender<Prepared>,
}

struct Prepared {
    index: usize,
    generation: usize,
    result: Result<PcmWindow, String>,
}

impl Request {
    fn prepare(self) {
        if self.current.load(Ordering::Acquire) != self.generation {
            return;
        }
        let result = PcmWindow::primed(&self.path, self.start_seconds);
        if self.current.load(Ordering::Acquire) == self.generation {
            let _ = self.reply.try_send(Prepared {
                index: self.index,
                generation: self.generation,
                result,
            });
        }
    }
}

impl PcmWindow {
    fn primed(path: &str, start_seconds: f64) -> Result<Self, String> {
        let mut reader = Self::open(path.as_ref())?;
        let start = (start_seconds * f64::from(reader.source_sample_rate)).floor() as usize;
        reader.position_near(start)?;
        reader.ensure_decoded_through(start.saturating_add(WSOLA_HOP_FRAMES));
        Ok(reader)
    }
}

#[derive(Clone)]
pub(super) struct ReaderWorker(SyncSender<Request>);

impl ReaderWorker {
    pub(super) fn new() -> Result<Self, String> {
        let (tx, rx) = sync_channel::<Request>(LIMIT);
        std::thread::Builder::new()
            .name("mixcanvas-reader-prefetch".into())
            .spawn(move || {
                for request in rx {
                    request.prepare();
                }
            })
            .map_err(|error| format!("Could not start reader preparation: {error}"))?;
        Ok(Self(tx))
    }
}

// A slot is reserved from dispatch until the clip starts. A result is never
// attached to a future PlacedClip: a seek need only flush this small window.
pub(super) struct LookAhead {
    #[cfg(test)]
    pub(super) hits: usize,
    worker: ReaderWorker,
    generation: Arc<AtomicUsize>,
    reply: SyncSender<Prepared>,
    replies: Receiver<Prepared>,
    ready: Vec<Prepared>,
    next: usize,
}

impl LookAhead {
    pub(super) fn new(worker: ReaderWorker) -> Self {
        let (reply, replies) = sync_channel(LIMIT);
        Self {
            worker,
            #[cfg(test)]
            hits: 0,
            generation: Arc::new(AtomicUsize::new(0)),
            reply,
            replies,
            ready: Vec::with_capacity(LIMIT),
            next: 0,
        }
    }

    fn schedule(&mut self, source: &TimelineMixSource, frame: usize) {
        let until = frame.saturating_add(source.output_sample_rate as usize / 2);
        let first = source.next_start_index;
        self.next = self.next.max(first);
        while self.next < first + LIMIT {
            let Some(clip) = source.clips.get(self.next) else {
                break;
            };
            if clip.start_frame > until {
                break;
            }
            if clip.start_frame <= frame {
                self.next += 1;
                continue;
            }
            let request = Request {
                index: self.next,
                path: Arc::clone(&clip.file_path),
                start_seconds: clip.source_position_at_timeline_frame(
                    clip.start_frame,
                    1,
                    source.output_sample_rate,
                    &source.tempo_map,
                ),
                generation: self.generation.load(Ordering::Relaxed),
                current: Arc::clone(&self.generation),
                reply: self.reply.clone(),
            };
            if self.worker.0.try_send(request).is_err() {
                break;
            }
            self.next += 1;
        }
    }

    fn drain(&mut self, first: usize, disposal: &Option<SyncSender<PcmWindow>>) {
        for result in self.replies.try_iter().take(LIMIT) {
            if result.index < first || result.generation != self.generation.load(Ordering::Relaxed)
            {
                result.discard(disposal);
            } else {
                self.ready.push(result);
            }
        }
    }

    pub(super) fn reset(&mut self, disposal: &Option<SyncSender<PcmWindow>>) {
        self.generation.fetch_add(1, Ordering::Release);
        self.next = 0;
        for result in self.ready.drain(..) {
            result.discard(disposal);
        }
        self.drain(usize::MAX, disposal);
    }

    pub(super) fn activate(
        &mut self,
        index: usize,
        clip: &mut PlacedClip,
        audible: u8,
        disposal: &Option<SyncSender<PcmWindow>>,
    ) {
        if let Some(slot) = self.ready.iter().position(|r| r.index == index) {
            let result = self.ready.swap_remove(slot);
            // A late unmute must position a fresh decoder near the playhead,
            // not decode every frame between the primed head and the cursor.
            if audible & (1 << clip.lane) == 0 {
                result.discard(disposal);
                return;
            }
            // A media share may have recovered since preparation failed.
            // Use the normal first-read path once in that case.
            if let Ok(reader) = result.result {
                #[cfg(test)]
                {
                    self.hits += 1;
                }
                clip.reader = Some(reader);
            }
        }
    }
}

impl Prepared {
    fn discard(self, disposal: &Option<SyncSender<PcmWindow>>) {
        if let (Some(tx), Ok(reader)) = (disposal, self.result) {
            drop(tx.try_send(reader));
        }
    }
}

impl TimelineMixSource {
    pub(super) fn prepare_upcoming(&mut self, frame: usize) {
        if !frame.is_multiple_of(TICK)
            && self
                .clips
                .get(self.next_start_index)
                .is_none_or(|clip| clip.start_frame > frame)
        {
            return;
        }
        if let Some(mut ahead) = self.look_ahead.take() {
            ahead.drain(self.next_start_index, &self.reader_disposal);
            ahead.schedule(self, frame);
            self.look_ahead = Some(ahead);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::timeline::reader_tests::{MP3, TURN, WAV, sequence};
    use rodio::Source;
    use std::time::Duration;

    fn manual(source: &mut TimelineMixSource) -> Receiver<Request> {
        let (tx, requests) = sync_channel(LIMIT);
        source.look_ahead = Some(LookAhead::new(ReaderWorker(tx)));
        source.prepare_upcoming(0);
        requests
    }

    #[test]
    fn primed_audio_matches_cold_open_with_trims_and_stretch() {
        for matching in [false, true] {
            let mut source = sequence(&[WAV, MP3, WAV], 3);
            for clip in &mut source.clips[1..] {
                clip.tempo_matching_enabled = matching;
                clip.trim_start_beats = 0.123;
                clip.source_bpm = 124.0;
            }
            let reference = source.clone();
            let requests = manual(&mut source);
            for job in requests.try_iter() {
                job.prepare();
            }
            assert!(source.by_ref().eq(reference));
            assert_eq!(source.look_ahead.as_ref().unwrap().hits, 2);
            source.check_read_errors().unwrap();
        }
    }

    #[test]
    fn an_unavailable_or_late_worker_cannot_delay_or_replace_the_current_clip() {
        let mut source = sequence(&[WAV, MP3], 2);
        let mut reference = source.clone();
        let requests = manual(&mut source);
        let late = requests.try_recv().unwrap();
        let n = TURN * 2 + 256;
        assert!(source.by_ref().take(n).eq(reference.by_ref().take(n)));
        late.prepare();
        assert!(source.by_ref().eq(reference));
        let ahead = source.look_ahead.as_ref().unwrap();
        assert_eq!(ahead.hits, 0);
        assert!(ahead.ready.is_empty());
    }

    #[test]
    fn seek_invalidates_queued_and_delivered_readers() {
        let mut source = sequence(&[WAV, MP3, WAV], 3);
        let requests = manual(&mut source);
        let outdated = requests.try_recv().unwrap();
        requests.try_recv().unwrap().prepare();
        source.prepare_upcoming(0);
        assert_eq!(source.look_ahead.as_ref().unwrap().ready.len(), 1);
        source.try_seek(Duration::ZERO).unwrap();
        outdated.prepare();
        let ahead = source.look_ahead.as_ref().unwrap();
        assert!(ahead.replies.try_recv().is_err() && ahead.ready.is_empty());
        let reference = source.clone();
        source.prepare_upcoming(0);
        for job in requests.try_iter() {
            job.prepare();
        }
        assert!(source.by_ref().eq(reference));
        assert_eq!(source.look_ahead.as_ref().unwrap().hits, 2);
    }

    #[test]
    fn muted_start_discards_primed_audio_and_unmute_matches_lazy_position() {
        let mut source = sequence(&[WAV, MP3], 2);
        let mut reference = source.clone();
        let requests = manual(&mut source);
        requests.try_recv().unwrap().prepare();
        source.set_audible_lane_mask(0);
        let n = TURN * 3;
        assert!(source.by_ref().take(n).eq(reference.by_ref().take(n)));
        assert!(source.clips[1].reader.is_none());
        source.set_audible_lane_mask(1);
        assert!(source.by_ref().eq(reference));
        source.check_read_errors().unwrap();
    }

    #[test]
    fn dense_starts_and_repeated_jumps_keep_the_window_bounded() {
        let mut source = sequence(&[WAV], 64);
        for (index, clip) in source.clips.iter_mut().enumerate() {
            clip.start_frame = index + 1;
        }
        let requests = manual(&mut source);
        for _ in 0..32 {
            source.try_seek(Duration::ZERO).unwrap();
            source.prepare_upcoming(0);
        }
        assert_eq!(requests.try_iter().count(), LIMIT);
        source.prepare_upcoming(0);
        for job in requests.try_iter() {
            job.prepare();
        }
        source.prepare_upcoming(0);
        assert_eq!(source.look_ahead.as_ref().unwrap().ready.len(), LIMIT);
        assert!(requests.try_recv().is_err());
    }
}
