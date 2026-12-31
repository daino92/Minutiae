//! Audio files and sample rate conversion.
//!
//! Tracks are always stored as 16 kHz mono 16-bit WAV. That is what Whisper
//! needs, and it takes about 115 MB per hour.

use std::{fs::File, io::BufWriter, path::Path};

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use rubato::{Fft, FixedSync, Resampler, audioadapter_buffers::owned::InterleavedOwned};

use crate::{Error, Result};

/// Sample rate of every stored track, in Hz.
pub const SAMPLE_RATE: u32 = 16_000;

const CHUNK_FRAMES: usize = 1024;

/// Reads a stored track as samples between -1 and 1.
///
/// # Errors
///
/// Fails if the file cannot be read or is not in the stored format.
pub fn read_track(path: &Path) -> Result<Vec<f32>> {
    let mut reader = WavReader::open(path).map_err(Error::wav(path))?;
    if reader.spec() != track_spec() {
        return Err(Error::wav(path)(hound::Error::Unsupported));
    }
    reader
        .samples::<i16>()
        .map(|sample| sample.map(|value| f32::from(value) / 32_768.0))
        .collect::<std::result::Result<_, _>>()
        .map_err(Error::wav(path))
}

/// Converts any PCM WAV file to a stored track. Returns its length in
/// milliseconds.
///
/// # Errors
///
/// Fails if the source is not a readable WAV file or the target cannot be
/// written.
pub fn import_wav(source: &Path, target: &Path) -> Result<u64> {
    let mut reader = WavReader::open(source).map_err(Error::wav(source))?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels);
    let mut writer = TrackWriter::create(target, spec.sample_rate)?;
    let mut frames = Vec::with_capacity(CHUNK_FRAMES * channels);

    let mut push = |sample: f32| -> Result<()> {
        frames.push(sample);
        if frames.len() == CHUNK_FRAMES * channels {
            writer.write(&to_mono(&frames, spec.channels))?;
            frames.clear();
        }
        Ok(())
    };
    match spec.sample_format {
        SampleFormat::Float => {
            for sample in reader.samples::<f32>() {
                push(sample.map_err(Error::wav(source))?)?;
            }
        }
        SampleFormat::Int => {
            let scale = 2_f32.powi(i32::from(spec.bits_per_sample) - 1);
            for sample in reader.samples::<i32>() {
                push(sample.map_err(Error::wav(source))? as f32 / scale)?;
            }
        }
    }
    writer.write(&to_mono(&frames, spec.channels))?;
    writer.finish()
}

/// Averages interleaved channels into one.
pub(crate) fn to_mono(interleaved: &[f32], channels: u16) -> Vec<f32> {
    interleaved
        .chunks_exact(usize::from(channels.max(1)))
        .map(|frame| frame.iter().sum::<f32>() / f32::from(channels.max(1)))
        .collect()
}

/// Writes mono samples of any rate as a stored track.
pub(crate) struct TrackWriter<'a> {
    path: &'a Path,
    file: WavWriter<BufWriter<File>>,
    resampler: StreamResampler,
}

impl<'a> TrackWriter<'a> {
    /// Creates the file. `input_rate` is the rate of the samples to come.
    pub(crate) fn create(path: &'a Path, input_rate: u32) -> Result<Self> {
        Ok(Self {
            path,
            resampler: StreamResampler::new(input_rate)?,
            file: WavWriter::create(path, track_spec()).map_err(Error::wav(path))?,
        })
    }

    /// Appends samples.
    pub(crate) fn write(&mut self, samples: &[f32]) -> Result<()> {
        let resampled = self.resampler.push(samples)?;
        self.append(&resampled)
    }

    /// Makes what was written so far readable, even after a crash.
    pub(crate) fn flush(&mut self) -> Result<()> {
        self.file.flush().map_err(Error::wav(self.path))
    }

    /// Completes the file and returns its length in milliseconds.
    pub(crate) fn finish(mut self) -> Result<u64> {
        let rest = self.resampler.finish()?;
        self.append(&rest)?;
        let frames = u64::from(self.file.duration());
        self.file.finalize().map_err(Error::wav(self.path))?;
        Ok(frames * 1000 / u64::from(SAMPLE_RATE))
    }

    fn append(&mut self, samples: &[f32]) -> Result<()> {
        for sample in samples {
            let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            self.file
                .write_sample(value)
                .map_err(Error::wav(self.path))?;
        }
        Ok(())
    }
}

/// Converts a stream of mono samples to [`SAMPLE_RATE`], keeping its length.
struct StreamResampler {
    /// `None` if the input already has the right rate.
    inner: Option<Fft<f32>>,
    input_rate: u32,
    pending: Vec<f32>,
    /// Frames still to drop from the start: the delay of the resampler.
    skip: usize,
    received: u64,
    produced: u64,
}

impl StreamResampler {
    fn new(input_rate: u32) -> Result<Self> {
        let inner = (input_rate != SAMPLE_RATE)
            .then(|| {
                Fft::new(
                    input_rate as usize,
                    SAMPLE_RATE as usize,
                    CHUNK_FRAMES,
                    1,
                    FixedSync::Input,
                )
            })
            .transpose()
            .map_err(|error| Error::Resample(error.to_string()))?;
        Ok(Self {
            skip: inner.as_ref().map_or(0, Resampler::output_delay),
            inner,
            input_rate,
            pending: Vec::new(),
            received: 0,
            produced: 0,
        })
    }

    fn push(&mut self, samples: &[f32]) -> Result<Vec<f32>> {
        self.received += samples.len() as u64;
        self.convert(samples)
    }

    /// Returns what is still inside the resampler.
    fn finish(&mut self) -> Result<Vec<f32>> {
        let expected =
            (self.received * u64::from(SAMPLE_RATE)).div_ceil(u64::from(self.input_rate));
        let mut rest = Vec::new();
        while self.produced < expected {
            rest.extend(self.convert(&[0.0; CHUNK_FRAMES])?);
        }
        let excess = usize::try_from(self.produced - expected).unwrap_or(rest.len());
        rest.truncate(rest.len().saturating_sub(excess));
        Ok(rest)
    }

    fn convert(&mut self, samples: &[f32]) -> Result<Vec<f32>> {
        let Some(inner) = &mut self.inner else {
            self.produced += samples.len() as u64;
            return Ok(samples.to_vec());
        };
        self.pending.extend_from_slice(samples);
        let mut output = Vec::new();
        loop {
            let needed = inner.input_frames_next();
            if self.pending.len() < needed {
                break;
            }
            let chunk: Vec<f32> = self.pending.drain(..needed).collect();
            let input = InterleavedOwned::new_from(chunk, 1, needed)
                .map_err(|error| Error::Resample(error.to_string()))?;
            let converted = inner
                .process(&input, None)
                .map_err(|error| Error::Resample(error.to_string()))?
                .take_data();
            let skipped = self.skip.min(converted.len());
            self.skip -= skipped;
            output.extend_from_slice(&converted[skipped..]);
        }
        self.produced += output.len() as u64;
        Ok(output)
    }
}

const fn track_spec() -> WavSpec {
    WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    fn tone(rate: u32, frames: u32) -> Vec<f32> {
        (0..frames)
            .map(|n| (n as f32 * 440.0 * TAU / rate as f32).sin() * 0.5)
            .collect()
    }

    #[test]
    fn channels_are_averaged() {
        assert_eq!(to_mono(&[1.0, 0.0, -1.0, -1.0], 2), [0.5, -1.0]);
    }

    #[test]
    fn resampling_keeps_length_and_timing() {
        for rate in [8_000, 16_000, 44_100, 48_000] {
            let mut resampler = StreamResampler::new(rate).unwrap();
            let mut output = Vec::new();
            for part in tone(rate, rate).chunks(777) {
                output.extend(resampler.push(part).unwrap());
            }
            output.extend(resampler.finish().unwrap());
            assert_eq!(output.len(), 16_000, "{rate}");

            let expected = tone(SAMPLE_RATE, SAMPLE_RATE);
            // The edges are distorted by the filter. The middle must match to
            // within a quarter of a sample: the filter's delay is not always
            // a whole number of samples.
            let tolerance = 0.5 * 440.0 * TAU / SAMPLE_RATE as f32 / 4.0;
            for n in 2_000..14_000 {
                let difference = (output[n] - expected[n]).abs();
                assert!(
                    difference < tolerance,
                    "rate {rate}, sample {n}: {difference}"
                );
            }
        }
    }

    #[test]
    fn stereo_wav_is_imported_as_a_track() {
        let folder = tempfile::tempdir().unwrap();
        let (source, target) = (folder.path().join("in.wav"), folder.path().join("out.wav"));
        let spec = WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&source, spec).unwrap();
        for sample in tone(48_000, 24_000) {
            for _ in 0..2 {
                writer.write_sample((sample * 8_388_607.0) as i32).unwrap();
            }
        }
        writer.finalize().unwrap();

        assert_eq!(import_wav(&source, &target).unwrap(), 500);
        let samples = read_track(&target).unwrap();
        assert_eq!(samples.len(), 8_000);
        let peak = samples.iter().fold(0_f32, |peak, s| peak.max(s.abs()));
        assert!((peak - 0.5).abs() < 0.02, "{peak}");
    }
}
