//! The sound of a movie, mixed from the tracks while they are recorded.

use std::{
    collections::VecDeque,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use crate::meeting::Track;

/// Sample rate of the mixed sound, in Hz.
pub(super) const RATE: u32 = 48_000;
/// Sound that nobody reads is kept this long.
const KEEP: Duration = Duration::from_secs(30);

/// Collects the samples of every track. The writer threads add to it and the
/// encoder of the movie reads from it, both on the clock of the recording.
#[derive(Debug, Default)]
pub(crate) struct Soundtrack {
    tracks: Mutex<[Samples; Track::ALL.len()]>,
}

impl Soundtrack {
    /// Adds mono samples. `position` is the number of frames before them.
    pub(crate) fn push(&self, track: Track, rate: u32, position: u64, samples: &[f32]) {
        let mut tracks = self.tracks.lock().unwrap_or_else(PoisonError::into_inner);
        for (samples_of_track, _) in tracks
            .iter_mut()
            .zip(Track::ALL)
            .filter(|(_, each)| *each == track)
        {
            samples_of_track.push(rate, position, samples);
        }
    }

    /// Mixes `frames` frames at [`RATE`], starting with frame `start`. What is
    /// missing is silent. Each moment can be read only once.
    pub(super) fn read(&self, start: u64, frames: u32) -> Vec<f32> {
        let mut tracks = self.tracks.lock().unwrap_or_else(PoisonError::into_inner);
        (start..start + u64::from(frames))
            .map(|frame| {
                let sum: f32 = tracks.iter_mut().map(|track| track.take(frame)).sum();
                sum.clamp(-1.0, 1.0)
            })
            .collect()
    }
}

#[derive(Debug, Default)]
struct Samples {
    rate: u32,
    /// Pieces in order, each with the position of its first sample.
    pieces: VecDeque<(u64, Vec<f32>)>,
}

impl Samples {
    fn push(&mut self, rate: u32, position: u64, samples: &[f32]) {
        self.rate = rate;
        let end = position + samples.len() as u64;
        self.pieces.push_back((position, samples.to_vec()));
        let oldest = end.saturating_sub(KEEP.as_secs() * u64::from(rate));
        self.forget_before(oldest);
    }

    fn forget_before(&mut self, position: u64) {
        while self
            .pieces
            .front()
            .is_some_and(|(start, samples)| start + samples.len() as u64 <= position)
        {
            self.pieces.pop_front();
        }
    }

    /// The sample at a frame counted at [`RATE`], between its two neighbours.
    fn take(&mut self, frame: u64) -> f32 {
        let scaled = frame * u64::from(self.rate);
        let position = scaled / u64::from(RATE);
        let part = (scaled % u64::from(RATE)) as f32 / RATE as f32;
        self.forget_before(position);
        let here = self.at(position);
        if part == 0.0 {
            return here;
        }
        here + (self.at(position + 1) - here) * part
    }

    fn at(&self, position: u64) -> f32 {
        self.pieces
            .iter()
            .take(2)
            .find_map(|(start, samples)| {
                let index = usize::try_from(position.checked_sub(*start)?).ok()?;
                samples.get(index).copied()
            })
            .unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_tracks_are_heard_at_the_right_time() {
        let sound = Soundtrack::default();
        sound.push(Track::Microphone, RATE, 0, &[0.1; 4]);
        sound.push(Track::System, RATE, 2, &[0.2; 4]);
        let mixed = sound.read(0, 8);
        let expected = [0.1, 0.1, 0.3, 0.3, 0.2, 0.2, 0.0, 0.0];
        for (sample, expected) in mixed.iter().zip(expected) {
            assert!((sample - expected).abs() < 1e-6, "{mixed:?}");
        }
    }

    #[test]
    fn other_rates_are_converted() {
        let sound = Soundtrack::default();
        sound.push(Track::System, RATE / 2, 0, &[0.0, 0.2]);
        sound.push(Track::System, RATE / 2, 2, &[0.4, 0.6]);
        let mixed = sound.read(0, 6);
        for (n, sample) in mixed.iter().enumerate() {
            assert!((sample - n as f32 * 0.1).abs() < 1e-6, "{mixed:?}");
        }
    }

    #[test]
    fn loud_sound_is_limited() {
        let sound = Soundtrack::default();
        sound.push(Track::Microphone, RATE, 0, &[0.9]);
        sound.push(Track::System, RATE, 0, &[0.9]);
        assert_eq!(sound.read(0, 1), [1.0]);
    }

    #[test]
    fn unread_sound_does_not_pile_up() {
        let sound = Soundtrack::default();
        for second in 0..100 {
            sound.push(Track::System, 10, second * 10, &[0.5; 10]);
        }
        let tracks = sound.tracks.lock().unwrap();
        let kept: usize = tracks.iter().map(|track| track.pieces.len()).sum();
        assert_eq!(kept, 30);
    }
}
