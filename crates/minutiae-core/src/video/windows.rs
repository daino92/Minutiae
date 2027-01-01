//! Video through Windows Graphics Capture and the encoder of Windows.
//!
//! Windows sends a picture only when the screen changes. The encoder asks for
//! one picture after the other, and for sound, and gets what was there at that
//! moment. So the movie cannot drift away from the audio tracks, and nothing
//! piles up if the encoder is slow.

use std::{
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::DirectXPixelFormat,
        Imaging::SoftwareBitmap,
        SizeInt32,
    },
    Media::{
        Core::{
            AudioStreamDescriptor, MediaStreamSample, MediaStreamSource,
            MediaStreamSourceSampleRequest, MediaStreamSourceSampleRequestDeferral,
            MediaStreamSourceSampleRequestedEventArgs, VideoStreamDescriptor,
        },
        MediaProperties::{
            AudioEncodingProperties, ContainerEncodingProperties, MediaEncodingProfile,
            MediaEncodingSubtypes, VideoEncodingProperties,
        },
        Transcoding::{MediaTranscoder, PrepareTranscodeResult},
    },
    Security::Cryptography::CryptographicBuffer,
    Storage::{
        FileAccessMode, StorageFile,
        Streams::{Buffer, IRandomAccessStream},
    },
    core::{Array, HSTRING, IInspectable, Interface},
};
use windows_capture::{
    d3d11::{SendDirectX, create_d3d_device, create_direct3d_device},
    graphics_capture_picker::{Error as PickerError, GraphicsCapturePicker},
};

use super::{
    FINISH_WAIT, FRAMES_PER_SECOND, State, VideoState, fail, failed, fit,
    picture::{Picture, Pictures, Size},
    soundtrack::{RATE, Soundtrack},
};
use crate::{Error, Result};

type WindowsResult<T> = windows::core::Result<T>;

/// Bits per second. Slides and faces change little.
const PICTURE_BITRATE: u32 = 1_500_000;
const SOUND_BITRATE: u32 = 96_000;
/// Frames of sound that the encoder gets at once: 20 ms.
const SOUND_FRAMES: u32 = RATE / 50;
/// Pictures and sound need this long to arrive before they are encoded.
const MARGIN: Duration = Duration::from_millis(500);
/// If the encoder is later than this, it skips pictures.
const MAX_LAG: Duration = Duration::from_secs(1);

/// What the user chose to record.
#[derive(Debug)]
pub struct VideoSource {
    item: GraphicsCaptureItem,
    /// Ends the thread of the dialog, which Windows 10 needs as long as the
    /// choice is used.
    _dialog: Option<Sender<()>>,
}

impl VideoSource {
    /// Whether this computer can record video.
    #[must_use]
    pub fn is_supported() -> bool {
        GraphicsCaptureSession::IsSupported().unwrap_or(false)
    }

    /// Lets the user choose a window or a screen in a dialog of Windows.
    /// Returns `None` if they cancel. It waits for the user.
    ///
    /// # Errors
    ///
    /// Fails if this version of Windows cannot record video or the dialog
    /// fails.
    pub fn choose() -> Result<Option<Self>> {
        if !Self::is_supported() {
            return Err(Error::VideoUnsupported);
        }
        let (sender, answer) = channel();
        let (dialog, closed) = channel();
        thread::Builder::new()
            .name("choose video".to_owned())
            .spawn(move || match GraphicsCapturePicker::pick_item() {
                Ok(Some(picked)) => {
                    let _ = sender.send(Ok(Some(picked.item.clone())));
                    // Returns when the other end is dropped.
                    let _ = closed.recv();
                }
                Ok(None) | Err(PickerError::Canceled) => {
                    let _ = sender.send(Ok(None));
                }
                Err(error) => {
                    let _ = sender.send(Err(failed(error)));
                }
            })
            .map_err(failed)?;
        let item = answer.recv().map_err(failed)??;
        Ok(item.map(|item| Self {
            item,
            _dialog: Some(dialog),
        }))
    }
}

/// A movie in progress.
pub(crate) struct VideoRecording {
    capture: Capture,
    timeline: Arc<Timeline>,
    state: State,
    /// Gets a message when the file is complete, or never will be.
    ended: Receiver<()>,
}

impl VideoRecording {
    /// Windows records only the picture, so the sound comes from the tracks.
    pub(crate) fn soundtrack() -> Option<Arc<Soundtrack>> {
        Some(Arc::default())
    }

    pub(crate) fn start(
        source: &VideoSource,
        path: &Path,
        started: Instant,
        sound: Option<Arc<Soundtrack>>,
    ) -> Result<Self> {
        let shown = source.item.Size().map_err(failed)?;
        let side = |length: i32| u32::try_from(length).unwrap_or(0);
        let (width, height) = fit((side(shown.Width), side(shown.Height)));
        let size = (width as usize, height as usize);

        let state = State::new(Mutex::new(VideoState::Recording));
        let timeline = Arc::new(Timeline {
            started,
            end: Mutex::new(None),
        });
        let pictures = Arc::new(Mutex::new(Pictures::default()));
        let capture = Capture::start(&source.item, size, &pictures, &timeline, &state)?;
        let feed = Feed {
            size,
            pictures,
            sound: sound.unwrap_or_default(),
            timeline: Arc::clone(&timeline),
        };
        let ended = encode(feed, path, &state).map_err(failed)?;
        Ok(Self {
            capture,
            timeline,
            state,
            ended,
        })
    }

    pub(crate) fn state(&self) -> VideoState {
        lock(&self.state).clone()
    }

    /// Ends the movie at this length and waits until it is complete.
    pub(crate) fn stop(self, length: Duration) -> VideoState {
        self.timeline.end_at(length);
        drop(self.capture);
        if self.ended.recv_timeout(FINISH_WAIT).is_err() {
            fail(
                &self.state,
                "the movie was not completed in time".to_owned(),
            );
        }
        lock(&self.state).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The clock that the movie shares with the audio tracks.
struct Timeline {
    started: Instant,
    /// The movie is this long. Unknown while it is recorded.
    end: Mutex<Option<Duration>>,
}

impl Timeline {
    /// Ends the movie. The first end counts.
    fn end_at(&self, length: Duration) {
        lock(&self.end).get_or_insert(length);
    }

    /// Waits until everything from this time has arrived. Returns `false` if
    /// the movie ends before it.
    fn wait_for(&self, time: Duration) -> bool {
        thread::sleep((time + MARGIN).saturating_sub(self.started.elapsed()));
        lock(&self.end).is_none_or(|end| time < end)
    }
}

/// Receives pictures of the chosen window or screen until it is dropped.
struct Capture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
}

impl Capture {
    fn start(
        item: &GraphicsCaptureItem,
        size: Size,
        pictures: &Arc<Mutex<Pictures>>,
        timeline: &Arc<Timeline>,
        state: &State,
    ) -> Result<Self> {
        const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
        let (device, _) = create_d3d_device().map_err(failed)?;
        let device = create_direct3d_device(&device).map_err(failed)?;
        let shown = item.Size().map_err(failed)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, 2, shown)
            .map_err(failed)?;
        let session = pool.CreateCaptureSession(item).map_err(failed)?;

        let end = {
            let (timeline, state) = (Arc::clone(timeline), Arc::clone(state));
            move |reason: String| {
                timeline.end_at(timeline.started.elapsed());
                fail(&state, reason);
            }
        };
        item.Closed(
            &TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new({
                let end = end.clone();
                move |_, _| {
                    end("The recorded window was closed.".to_owned());
                    Ok(())
                }
            }),
        )
        .map_err(failed)?;

        let device = SendDirectX::new(device);
        let pictures = Arc::clone(pictures);
        let timeline = Arc::clone(timeline);
        // When the last picture appeared, and the size of the screen then.
        let last = Mutex::new((None::<Duration>, shown));
        let receive = move |pool: &Direct3D11CaptureFramePool| -> WindowsResult<()> {
            // The whole wrapper must move here, and not only what is in it.
            let device = &device;
            let frame = pool.TryGetNextFrame()?;
            let now = timeline.started.elapsed();
            let shown = frame.ContentSize()?;
            let mut last = lock(&last);
            let resized = shown != last.1;
            // A little less than the distance, or jitter would skip pictures.
            let distance = Duration::from_secs(1) / FRAMES_PER_SECOND * 3 / 4;
            if resized || last.0.is_none_or(|last| now >= last + distance) {
                let picture = read(&frame.Surface()?, shown, size)?;
                lock(&pictures).push(now, picture);
                last.0 = Some(now);
            }
            if resized {
                last.1 = shown;
                drop(frame);
                pool.Recreate(&device.0, FORMAT, 2, shown)?;
            }
            Ok(())
        };
        pool.FrameArrived(
            &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |pool, _| {
                if let Some(pool) = pool.as_ref()
                    && let Err(error) = receive(pool)
                {
                    end(error.to_string());
                }
                Ok(())
            }),
        )
        .map_err(failed)?;
        session.StartCapture().map_err(failed)?;
        Ok(Self { pool, session })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // Nothing can be done if this fails.
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Copies a picture out of the graphics card. `shown` is the part in use.
fn read(
    surface: &windows::Graphics::DirectX::Direct3D11::IDirect3DSurface,
    shown: SizeInt32,
    size: Size,
) -> WindowsResult<Picture> {
    let bitmap = SoftwareBitmap::CreateCopyFromSurfaceAsync(surface)?.join()?;
    let side = |length: i32| usize::try_from(length).unwrap_or(0);
    let (width, height) = (side(bitmap.PixelWidth()?), side(bitmap.PixelHeight()?));
    let buffer = Buffer::Create(u32::try_from(width * height * 4).unwrap_or(u32::MAX))?;
    bitmap.CopyToBuffer(&buffer)?;
    let mut pixels = Array::new();
    CryptographicBuffer::CopyToByteArray(&buffer, &mut pixels)?;

    let used = (side(shown.Width).min(width), side(shown.Height).min(height));
    if used == (width, height) {
        return Ok(Picture::from_bgra(&pixels, used, size));
    }
    // The window became smaller, and the rest of the surface is old.
    let part: Vec<u8> = pixels
        .chunks_exact((width * 4).max(1))
        .take(used.1)
        .flat_map(|line| &line[..used.0 * 4])
        .copied()
        .collect();
    Ok(Picture::from_bgra(&part, used, size))
}

/// Everything that the encoder asks for.
struct Feed {
    size: Size,
    pictures: Arc<Mutex<Pictures>>,
    sound: Arc<Soundtrack>,
    timeline: Arc<Timeline>,
}

/// A question of the encoder, which waits for the answer.
type Question = (
    MediaStreamSourceSampleRequest,
    MediaStreamSourceSampleRequestDeferral,
);

/// Starts the encoder. The returned channel tells when the file is complete.
fn encode(feed: Feed, path: &Path, state: &State) -> WindowsResult<Receiver<()>> {
    let width = u32::try_from(feed.size.0).unwrap_or(0);
    let height = u32::try_from(feed.size.1).unwrap_or(0);
    let source = media_source(width, height)?;
    let (pictures, picture_questions) = channel::<Question>();
    let (sounds, sound_questions) = channel::<Question>();
    source.SampleRequested(&TypedEventHandler::<
        MediaStreamSource,
        MediaStreamSourceSampleRequestedEventArgs,
    >::new(move |_, asked| {
        let Some(asked) = asked.as_ref() else {
            return Ok(());
        };
        let request = asked.Request()?;
        let is_sound = request
            .StreamDescriptor()?
            .cast::<AudioStreamDescriptor>()
            .is_ok();
        let question = (request.clone(), request.GetDeferral()?);
        // The answer may take a while, and this thread must not wait.
        let answerer = if is_sound { &sounds } else { &pictures };
        if let Err(question) = answerer.send(question) {
            question.0.1.Complete()?;
        }
        Ok(())
    }))?;

    let Feed {
        size,
        pictures,
        sound,
        timeline,
    } = feed;
    let mut next_picture = PictureTimes::default();
    answer("video pictures", picture_questions, state, {
        let timeline = Arc::clone(&timeline);
        let black = Arc::new(Picture::black(size));
        move || {
            let time = next_picture.next(timeline.started.elapsed());
            if !timeline.wait_for(time) {
                return Ok(None);
            }
            let picture = lock(&pictures).at(time);
            let Picture(data) = &*picture.unwrap_or_else(|| Arc::clone(&black));
            sample(data, time, Duration::from_secs(1) / FRAMES_PER_SECOND).map(Some)
        }
    })?;
    let mut position = 0;
    answer("video sound", sound_questions, state, move || {
        let time = Duration::from_micros(position * 1_000_000 / u64::from(RATE));
        if !timeline.wait_for(time) {
            return Ok(None);
        }
        let data: Vec<u8> = sound
            .read(position, SOUND_FRAMES)
            .into_iter()
            .flat_map(|sample| ((sample * f32::from(i16::MAX)) as i16).to_le_bytes())
            .collect();
        position += u64::from(SOUND_FRAMES);
        sample(&data, time, Duration::from_millis(20)).map(Some)
    })?;

    let (ready, prepared) = channel();
    let (sender, ended) = channel();
    let state = Arc::clone(state);
    let path = path.to_owned();
    spawn("video encoder", move || {
        // The output belongs to this thread from start to end.
        match prepare(&source, &path, width, height) {
            Ok((movie, output)) => {
                let _ = ready.send(Ok(()));
                if let Err(reason) = write_movie(&movie) {
                    fail(&state, reason);
                }
                // The file is complete only after this.
                drop(movie);
                let _ = output.Close();
            }
            Err(error) => {
                let _ = ready.send(Err(error));
            }
        }
        let _ = sender.send(());
    })?;
    prepared
        .recv()
        .map_err(|error| windows::core::Error::from(std::io::Error::other(error)))??;
    Ok(ended)
}

fn prepare(
    source: &MediaStreamSource,
    path: &Path,
    width: u32,
    height: u32,
) -> WindowsResult<(PrepareTranscodeResult, IRandomAccessStream)> {
    let output = open(path)?;
    let transcoder = MediaTranscoder::new()?;
    transcoder.SetHardwareAccelerationEnabled(true)?;
    let movie = transcoder
        .PrepareMediaStreamSourceTranscodeAsync(source, &output, &profile(width, height)?)?
        .join()?;
    Ok((movie, output))
}

fn write_movie(movie: &PrepareTranscodeResult) -> std::result::Result<(), String> {
    let text = |error: windows::core::Error| error.to_string();
    if !movie.CanTranscode().map_err(text)? {
        let reason = movie.FailureReason().map_err(text)?;
        return Err(format!("Windows has no encoder for it ({})", reason.0));
    }
    movie.TranscodeAsync().and_then(|a| a.join()).map_err(text)
}

/// Answers questions of the encoder on a thread of its own. `None` ends the
/// stream.
fn answer(
    name: &str,
    questions: Receiver<Question>,
    state: &State,
    mut next: impl FnMut() -> WindowsResult<Option<MediaStreamSample>> + Send + 'static,
) -> WindowsResult<()> {
    let state = Arc::clone(state);
    spawn(name, move || {
        for (request, waiting) in questions {
            let answered = next().and_then(|sample| request.SetSample(sample.as_ref()));
            // Without this the encoder would wait forever.
            if let Err(error) = answered.and(waiting.Complete()) {
                fail(&state, error.to_string());
            }
        }
    })
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> WindowsResult<()> {
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(work)
        .map(drop)
        .map_err(windows::core::Error::from)
}

/// The times of the pictures, which are all at the same distance unless the
/// encoder is late.
#[derive(Default)]
struct PictureTimes(u32);

impl PictureTimes {
    fn next(&mut self, now: Duration) -> Duration {
        let time = |number: u32| Duration::from_secs(1) * number / FRAMES_PER_SECOND;
        let due = now.saturating_sub(MARGIN);
        // The first picture is always at zero, where the sound starts.
        if self.0 > 0 && due > time(self.0) + MAX_LAG {
            self.0 = (due.as_secs_f64() * f64::from(FRAMES_PER_SECOND)) as u32;
        }
        let next = time(self.0);
        self.0 += 1;
        next
    }
}

fn sample(data: &[u8], time: Duration, length: Duration) -> WindowsResult<MediaStreamSample> {
    let buffer = CryptographicBuffer::CreateFromByteArray(data)?;
    let sample = MediaStreamSample::CreateFromBuffer(&buffer, TimeSpan::from(time))?;
    sample.SetDuration(TimeSpan::from(length))?;
    Ok(sample)
}

/// Describes the raw pictures and sound.
fn media_source(width: u32, height: u32) -> WindowsResult<MediaStreamSource> {
    let picture = VideoEncodingProperties::CreateUncompressed(
        &MediaEncodingSubtypes::Nv12()?,
        width,
        height,
    )?;
    picture.FrameRate()?.SetNumerator(FRAMES_PER_SECOND)?;
    picture.FrameRate()?.SetDenominator(1)?;
    MediaStreamSource::CreateFromDescriptors(
        &VideoStreamDescriptor::Create(&picture)?,
        &AudioStreamDescriptor::Create(&AudioEncodingProperties::CreatePcm(RATE, 1, 16)?)?,
    )
}

/// Describes the movie: H.264 and AAC in an MP4 file.
fn profile(width: u32, height: u32) -> WindowsResult<MediaEncodingProfile> {
    let picture = VideoEncodingProperties::CreateH264()?;
    picture.SetWidth(width)?;
    picture.SetHeight(height)?;
    picture.SetBitrate(PICTURE_BITRATE)?;
    picture.FrameRate()?.SetNumerator(FRAMES_PER_SECOND)?;
    picture.FrameRate()?.SetDenominator(1)?;
    picture.PixelAspectRatio()?.SetNumerator(1)?;
    picture.PixelAspectRatio()?.SetDenominator(1)?;
    let container = ContainerEncodingProperties::new()?;
    container.SetSubtype(&MediaEncodingSubtypes::Mpeg4()?)?;
    let profile = MediaEncodingProfile::new()?;
    profile.SetVideo(&picture)?;
    profile.SetAudio(&AudioEncodingProperties::CreateAac(RATE, 1, SOUND_BITRATE)?)?;
    profile.SetContainer(&container)?;
    Ok(profile)
}

/// Creates the file. Windows opens only existing ones, by their full path.
fn open(path: &Path) -> WindowsResult<IRandomAccessStream> {
    std::fs::File::create(path)?;
    let path = std::path::absolute(path)?;
    StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_path()))?
        .join()?
        .OpenAsync(FileAccessMode::ReadWrite)?
        .join()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use windows_capture::{monitor::Monitor, settings::GraphicsCaptureItemType};

    use super::*;
    use crate::meeting::Track;

    #[test]
    fn a_late_encoder_skips_pictures_but_not_the_first() {
        let second = Duration::from_secs(1);
        let mut times = PictureTimes::default();
        assert_eq!(times.next(second * 5), Duration::ZERO);
        // 4.5 seconds lie between two pictures; the earlier one counts.
        assert_eq!(times.next(second * 5), second * 67 / 15);
        assert_eq!(times.next(second * 5), second * 68 / 15);
    }

    /// Records the first screen for five seconds, with a tone as its sound.
    /// `MINUTIAE_TEST_MOVIE` names the file, so that it can be inspected.
    #[test]
    #[ignore = "needs a screen"]
    fn a_screen_becomes_a_movie() {
        let path = std::env::var_os("MINUTIAE_TEST_MOVIE").unwrap();
        // Without the dialog, Windows lets only the older interface choose.
        let screen = Monitor::primary().unwrap().try_into().unwrap();
        let GraphicsCaptureItemType::Monitor((item, _)) = screen else {
            panic!("the screen is not a screen");
        };
        let source = VideoSource {
            item,
            _dialog: None,
        };
        let sound = VideoRecording::soundtrack();
        let started = Instant::now();
        let recording =
            VideoRecording::start(&source, Path::new(&path), started, sound.clone()).unwrap();
        let sound = sound.unwrap();
        for part in 0..50_u64 {
            let start = part * 4_800;
            let tone: Vec<f32> = (start..start + 4_800)
                .map(|n| (n as f32 * 440.0 * TAU / RATE as f32).sin() * 0.3)
                .collect();
            sound.push(Track::System, RATE, start, &tone);
            let next = Duration::from_millis(100) * (part as u32 + 1);
            thread::sleep(next.saturating_sub(started.elapsed()));
        }
        assert_eq!(recording.stop(started.elapsed()), VideoState::Recording);
        assert!(std::fs::metadata(&path).unwrap().len() > 10_000);
    }
}
