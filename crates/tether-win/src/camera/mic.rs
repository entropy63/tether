//! This PC's microphone for a recording of the phone's camera: the one that is chosen in Windows, as AAC.
//! It is open as long as [`Ear`] lives, and never otherwise.

use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::core::{Error, Result, GUID};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_DeviceDesc;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, E_ACCESSDENIED, E_FAIL};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_E_DEVICE_IN_USE,
    AUDCLNT_E_EXCLUSIVE_MODE_ONLY, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use crate::sound_check::text;

/// Samples a second, one channel.
const RATE: u32 = 48_000;
/// Samples in one frame of AAC.
const FRAME: usize = 1024;
/// Bytes a second: 128 kbit/s, as the phone's.
const BYTES: u32 = 16_000;
/// So many samples are put in or taken out at a time: 2 ms.
const STEP: usize = 96;
/// What Windows has collected is fetched this often. It keeps ten times as much.
const FETCH: Duration = Duration::from_millis(40);
/// After a failure it is tried again.
const AGAIN: Duration = Duration::from_secs(5);
/// Windows' times are as exact as that. What is further off is a gap.
const GAP: Duration = Duration::from_millis(20);

/// Why there is no sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoEar {
    /// No microphone is connected.
    None,
    /// Windows does not let programs have it.
    Off,
    /// Another program has it for itself.
    Taken,
    Failed,
}

impl From<Error> for NoEar {
    fn from(error: Error) -> Self {
        match error.code() {
            E_ACCESSDENIED => NoEar::Off,
            AUDCLNT_E_DEVICE_IN_USE | AUDCLNT_E_EXCLUSIVE_MODE_ONLY => NoEar::Taken,
            code if code == ERROR_NOT_FOUND.to_hresult() => NoEar::None,
            code => {
                log::warn!("camera: the microphone failed, windows code {:#x}", code.0);
                NoEar::Failed
            }
        }
    }
}

/// One frame of AAC.
#[derive(Clone, Debug)]
pub struct Sound {
    /// When the first sample that a decoder gives for it was heard.
    pub at: Instant,
    /// So many samples more than were heard are in what came before that, as [`Ear::shift`] asked for.
    pub shifted: i64,
    pub data: Vec<u8>,
}

type Hears = dyn Fn(std::result::Result<Sound, NoEar>) + Send;

#[derive(Default)]
struct Wish {
    over: Mutex<bool>,
    ends: Condvar,
    shift: AtomicI64,
}

impl Wish {
    /// Whether it is over, at the latest after so long.
    fn waits(&self, time: Duration) -> bool {
        let over = self.over.lock().unwrap_or_else(PoisonError::into_inner);
        *self.ends.wait_timeout_while(over, time, |over| !*over).unwrap_or_else(PoisonError::into_inner).0
    }
}

/// The microphone is open until this is dropped. Neither opening nor closing waits for it.
pub struct Ear(Arc<Wish>);

impl Ear {
    /// `hears` is called from another thread. After an error it goes on trying.
    pub fn open(hears: Box<Hears>) -> Self {
        Self::with(hears, AGAIN, listens)
    }

    fn with(
        hears: Box<Hears>,
        again: Duration,
        listens: impl Fn(&Wish, &Hears) -> std::result::Result<(), NoEar> + Send + 'static,
    ) -> Self {
        let wish = Arc::new(Wish::default());
        let waits = wish.clone();
        let run = move || {
            while let Err(why) = listens(&waits, &*hears) {
                hears(Err(why));
                if waits.waits(again) {
                    return;
                }
            }
        };
        if let Err(error) = std::thread::Builder::new().name("camera-ear".into()).spawn(run) {
            log::warn!("camera: no thread for the microphone: {error}");
        }
        Self(wish)
    }

    /// So many samples more than were heard, or fewer, in all since it was opened.
    pub fn shift(&self, samples: i64) {
        self.0.shift.store(samples, Relaxed);
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        *self.0.over.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.0.ends.notify_all();
    }
}

/// What Windows calls the microphone that is chosen in it, if there is one, and why it would give nothing, as far
/// as Windows tells without opening it.
pub fn chosen_ear() -> (Option<String>, Option<NoEar>) {
    // SAFETY: fine if this thread is already set up. The properties are opened for reading.
    let (device, store) = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let device = chosen();
        let store = device.as_ref().ok().and_then(|device| device.OpenPropertyStore(STGM_READ).ok());
        (device, store)
    };
    let name = store.map(|store| text(&store, &PKEY_Device_DeviceDesc)).filter(|name| !name.is_empty());
    (name, if forbidden() { Some(NoEar::Off) } else { device.err().map(NoEar::from) })
}

/// The switches for it in Windows' privacy settings: for all, for this person, and for programs like this one.
fn forbidden() -> bool {
    const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    let (all, own) = (windows_registry::LOCAL_MACHINE, windows_registry::CURRENT_USER);
    let places = [(all, STORE.to_string()), (own, STORE.to_string()), (own, format!(r"{STORE}\NonPackaged"))];
    places.iter().any(|(root, path)| {
        root.open(path).and_then(|key| key.get_string("Value")).is_ok_and(|value| value.eq_ignore_ascii_case("deny"))
    })
}

fn chosen() -> Result<IMMDevice> {
    // SAFETY: plain questions to the system's list of devices.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDefaultAudioEndpoint(eCapture, eConsole)
    }
}

/// Until it is over, or fails.
fn listens(wish: &Wish, hears: &Hears) -> std::result::Result<(), NoEar> {
    if forbidden() {
        return Err(NoEar::Off);
    }
    let mut hearing = Hearing::new()?;
    // SAFETY: WASAPI as Microsoft describes it; what Windows lends is given back before the next question.
    unsafe {
        let client: IAudioClient = chosen()?.Activate(CLSCTX_ALL, None)?;
        // Whatever the microphone has, Windows makes this of it.
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let how = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let keeps = FETCH.as_nanos() as i64 / 100 * 10;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, how, keeps, 0, &format, None)?;
        let source: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        while !wish.waits(FETCH) {
            while source.GetNextPacketSize()? > 0 {
                let (mut from, mut many, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0);
                source.GetBuffer(&mut from, &mut many, &mut flags, None, Some(&mut time))?;
                let told = |flag: i32| flags & flag as u32 != 0;
                let samples = if from.is_null() || told(AUDCLNT_BUFFERFLAGS_SILENT.0) {
                    vec![0; many as usize]
                } else {
                    std::slice::from_raw_parts(from.cast::<i16>(), many as usize).to_vec()
                };
                source.ReleaseBuffer(many)?;
                let at = if told(AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0) {
                    Instant::now().checked_sub(length(many as usize))
                } else {
                    moment(time)
                };
                let Some(at) = at else { continue };
                for sound in hearing.hears(&samples, at, wish.shift.load(Relaxed))? {
                    hears(Ok(sound));
                }
            }
        }
        // What fails here does not matter any more.
        let _ = client.Stop();
    }
    Ok(())
}

/// Of Windows' clock, in units of 100 ns. That is the clock of [`Instant`] too.
fn moment(time: u64) -> Option<Instant> {
    let (mut ticks, mut second) = (0, 0);
    // SAFETY: both only write one number.
    unsafe {
        QueryPerformanceFrequency(&mut second).ok()?;
        QueryPerformanceCounter(&mut ticks).ok()?;
    }
    let now = (i128::from(ticks) * 10_000_000 / i128::from(second.max(1))) as u64;
    Instant::now().checked_sub(Duration::from_nanos(now.saturating_sub(time) * 100))
}

fn length(samples: usize) -> Duration {
    Duration::from_nanos(samples as u64 * 1_000_000_000 / u64::from(RATE))
}

/// From samples as they come to frames of AAC that know when they were heard.
#[doc(hidden)]
pub struct Hearing {
    aac: Aac,
    /// Not enough for a frame yet, and when the last one of them ends.
    held: Vec<i16>,
    end: Option<Instant>,
    shifted: i64,
    /// Of the frames that the encoder has not given yet. It keeps some, but what a decoder makes of its first is
    /// what was in the first that it got, and so on.
    begun: VecDeque<(Instant, i64)>,
}

impl Hearing {
    /// Media Foundation must be there, which it is not in every Windows.
    pub fn new() -> Result<Self> {
        Ok(Self { aac: Aac::new()?, held: Vec::new(), end: None, shifted: 0, begun: VecDeque::new() })
    }

    /// `at`: when the first of them was heard. `shift`: as [`Ear::shift`].
    pub fn hears(&mut self, samples: &[i16], at: Instant, shift: i64) -> Result<Vec<Sound>> {
        let gap = |end: Instant| at.saturating_duration_since(end).max(end.saturating_duration_since(at)) > GAP;
        if self.end.is_some_and(gap) {
            self.held.clear();
        }
        self.held.extend(samples);
        let end = at + length(samples.len());
        self.end = Some(end);
        let mut all = Vec::new();
        while self.held.len() >= FRAME + STEP {
            self.begun.push_back((end - length(self.held.len()), self.shifted));
            let off = shift - self.shifted;
            if off.unsigned_abs() >= STEP as u64 {
                moves(&mut self.held, off > 0);
                self.shifted += off.signum() * STEP as i64;
            }
            let rest = self.held.split_off(FRAME);
            let frame = std::mem::replace(&mut self.held, rest);
            for data in self.aac.takes(&frame)? {
                let Some((at, shifted)) = self.begun.pop_front() else { continue };
                all.push(Sound { at, shifted, data });
            }
        }
        Ok(all)
    }
}

/// Puts [`STEP`] samples in, or takes them out, where the first [`FRAME`] are most quiet. They go over into what
/// is beside them, so that nothing clicks.
fn moves(held: &mut Vec<i16>, more: bool) {
    let loud = |at: &usize| held[*at..at + 2 * STEP].iter().map(|s| i64::from(*s).pow(2)).sum::<i64>();
    let at = (0..=FRAME - 2 * STEP).step_by(32).min_by_key(loud).unwrap_or(0);
    let (one, two) = (&held[at..at + STEP], &held[at + STEP..at + 2 * STEP]);
    let (from, to) = if more { (two, one) } else { (one, two) };
    let over = |(i, (from, to)): (usize, (&i16, &i16))| {
        let (i, all) = (i as i32, STEP as i32);
        ((i32::from(*from) * (all - i) + i32::from(*to) * i) / all) as i16
    };
    let between: Vec<i16> = from.iter().zip(to).enumerate().map(over).collect();
    if more {
        held.splice(at + STEP..at + STEP, between);
    } else {
        held.splice(at..at + 2 * STEP, between);
    }
}

/// Windows' own encoder.
struct Aac {
    encoder: IMFTransform,
    /// So many samples so far. It wants times, but what counts are those of [`Hearing`].
    taken: u64,
}

// SAFETY: it belongs to no apartment, and is used by one thread at a time.
unsafe impl Send for Aac {}

fn kind(format: &GUID) -> Result<IMFMediaType> {
    // SAFETY: a new media type.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, format)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
        Ok(kind)
    }
}

impl Aac {
    fn new() -> Result<Self> {
        // SAFETY: in the order Media Foundation asks.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let made = || {
                let encoder: IMFTransform = CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?;
                let samples = kind(&MFAudioFormat_PCM)?;
                samples.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
                samples.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 2)?;
                encoder.SetInputType(0, &samples, 0)?;
                let sound = kind(&MFAudioFormat_AAC)?;
                sound.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, BYTES)?;
                sound.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
                encoder.SetOutputType(0, &sound, 0)?;
                encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                Ok(Self { encoder, taken: 0 })
            };
            // What began is ended once: see `Drop`.
            made().inspect_err(|_| {
                let _ = MFShutdown();
            })
        }
    }

    /// The encoder keeps some for itself: what it gives belongs to what it got before.
    fn takes(&mut self, samples: &[i16]) -> Result<Vec<Vec<u8>>> {
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        // SAFETY: the memory is written while it is locked, and as much as it was made for.
        unsafe {
            let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            let time = |samples: u64| (samples * 10_000_000 / u64::from(RATE)) as i64;
            sample.SetSampleTime(time(self.taken))?;
            sample.SetSampleDuration(time(samples.len() as u64))?;
            self.encoder.ProcessInput(0, &sample, 0)?;
        }
        self.taken += samples.len() as u64;
        let mut all = Vec::new();
        while let Some(frame) = self.gives()? {
            all.push(frame);
        }
        Ok(all)
    }

    fn gives(&mut self) -> Result<Option<Vec<u8>>> {
        // SAFETY: what is lent to the encoder is taken back whatever it says, and read only while it is locked.
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&MFCreateMemoryBuffer(self.encoder.GetOutputStreamInfo(0)?.cbSize.max(2048))?)?;
            let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(Some(sample)), ..Default::default() }];
            let done = self.encoder.ProcessOutput(0, &mut out, &mut 0);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            drop(ManuallyDrop::take(&mut out[0].pEvents));
            match done {
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                other => other?,
            }
            let buffer = sample.ok_or(E_FAIL)?.ConvertToContiguousBuffer()?;
            let (mut from, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut from, None, Some(&mut length))?;
            let data = std::slice::from_raw_parts(from, length as usize).to_vec();
            buffer.Unlock()?;
            Ok(Some(data))
        }
    }
}

impl Drop for Aac {
    fn drop(&mut self) {
        // SAFETY: as often as it was begun. Only the counter goes down; what is still held stays good.
        unsafe {
            let _ = MFShutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    use std::sync::mpsc::channel;

    use super::*;

    /// Windows' decoder: each frame gives 1024 samples.
    fn decoded(frames: &[Vec<u8>]) -> Vec<i16> {
        let made = || -> Result<Vec<i16>> {
            // SAFETY: as for the encoder.
            unsafe {
                let decoder: IMFTransform = CoCreateInstance(&CMSAACDecMFT, None, CLSCTX_INPROC_SERVER)?;
                let sound = kind(&MFAudioFormat_AAC)?;
                sound.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
                // 12 bytes of HEAACWAVEINFO behind its WAVEFORMATEX, and then the two that say what it is.
                sound.SetBlob(&MF_MT_USER_DATA, &[0, 0, 0xFE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x11, 0x88])?;
                decoder.SetInputType(0, &sound, 0)?;
                decoder.SetOutputType(0, &kind(&MFAudioFormat_PCM)?, 0)?;
                let mut aac = Aac { encoder: decoder, taken: 0 };
                // It is counted down when that goes.
                MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
                let mut all = Vec::new();
                for frame in frames {
                    let buffer = MFCreateMemoryBuffer(frame.len() as u32)?;
                    let mut to = std::ptr::null_mut();
                    buffer.Lock(&mut to, None, None)?;
                    std::ptr::copy_nonoverlapping(frame.as_ptr(), to, frame.len());
                    buffer.Unlock()?;
                    buffer.SetCurrentLength(frame.len() as u32)?;
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&buffer)?;
                    sample.SetSampleTime((aac.taken * 10_000_000 / u64::from(RATE)) as i64)?;
                    aac.taken += FRAME as u64;
                    aac.encoder.ProcessInput(0, &sample, 0)?;
                    while let Some(bytes) = aac.gives()? {
                        all.extend(bytes.as_chunks().0.iter().map(|two| i16::from_le_bytes(*two)));
                    }
                }
                // And what it has kept for itself.
                aac.encoder.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
                while let Some(bytes) = aac.gives()? {
                    all.extend(bytes.as_chunks().0.iter().map(|two| i16::from_le_bytes(*two)));
                }
                Ok(all)
            }
        };
        made().expect("Windows' own decoder")
    }

    fn tone(at: usize) -> i16 {
        ((at as f64 / 48.0 * std::f64::consts::TAU).sin() * 12_000.0) as i16
    }

    #[test]
    fn a_frame_knows_when_it_was_heard() {
        let mut hearing = Hearing::new().unwrap();
        let begun = Instant::now();
        // Silence, and a beep after half a second. It comes in pieces of 10 ms, as from Windows.
        let beep = RATE as usize / 2;
        let all: Vec<i16> = (0..RATE as usize).map(|i| if i < beep { 0 } else { tone(i) }).collect();
        let pieces = all.chunks(480).enumerate();
        let sounds: Vec<Sound> =
            pieces.flat_map(|(i, piece)| hearing.hears(piece, begun + length(i * 480), 0).unwrap()).collect();
        assert!(sounds.iter().all(|sound| sound.data.len() < 1536 && sound.shifted == 0));
        let frames: Vec<_> = sounds.iter().map(|sound| sound.data.clone()).collect();
        let back = decoded(&frames);
        assert_eq!(back.len(), frames.len() * FRAME);
        let first = back.iter().position(|s| s.unsigned_abs() > 4000).unwrap();
        // The frame it is in, and where in that.
        let at = sounds[first / FRAME].at + length(first % FRAME);
        let due = begun + length(beep);
        let off = at.saturating_duration_since(due).max(due.saturating_duration_since(at));
        assert!(off < Duration::from_millis(2), "{off:?}");
    }

    #[test]
    fn silence_is_the_shortest_frame() {
        let mut hearing = Hearing::new().unwrap();
        let at = Instant::now();
        let all: Vec<i16> = (0..8 * FRAME + STEP).map(tone).collect();
        let sounds = hearing.hears(&all, at, 0).unwrap();
        let mut frames: Vec<_> = sounds.into_iter().map(|sound| sound.data).collect();
        let before = frames.len();
        frames.extend(vec![vec![0, 0, 0, 7]; 6]);
        let back = decoded(&frames);
        assert_eq!(back.len(), frames.len() * FRAME);
        // The first one still has the end of the sound in it.
        assert!(back[(before + 1) * FRAME..].iter().all(|s| s.unsigned_abs() < 4), "not silent");
    }

    #[test]
    fn it_grows_and_shrinks_without_a_click() {
        for more in [true, false] {
            // A tone that is quiet in one place.
            let quiet = |at: usize| if (500..800).contains(&at) { tone(at) / 20 } else { tone(at) };
            let mut held: Vec<i16> = (0..FRAME + STEP).map(quiet).collect();
            moves(&mut held, more);
            assert_eq!(held.len(), if more { FRAME + 2 * STEP } else { FRAME });
            assert!((0..500).all(|at| held[at] == tone(at)), "it is done where it is quiet");
            let end = held.len();
            assert!((1..=FRAME + STEP - 800).all(|n| held[end - n] == tone(FRAME + STEP - n)));
            let steps = held[500..700].windows(2).map(|two| two[0].abs_diff(two[1])).skip(1).max();
            assert!(steps.unwrap() < 400, "{steps:?}");
        }
        // Only as much as was asked for, and each frame says what was done before it.
        let mut hearing = Hearing::new().unwrap();
        let (begun, mut all) = (Instant::now(), Vec::new());
        for i in 0..200 {
            all.extend(hearing.hears(&[0; 480], begun + length(i * 480), 200).unwrap());
        }
        let shifted: Vec<_> = all.iter().map(|sound| sound.shifted).collect();
        assert_eq!((&shifted[..3], shifted.iter().max()), (&[0, 96, 192][..], Some(&192)));
        let first = all[0].at;
        for (i, sound) in all.iter().enumerate() {
            let due = first + length(i * FRAME) - length(sound.shifted as usize);
            assert!(
                sound.at.saturating_duration_since(due).max(due.saturating_duration_since(sound.at)).as_micros() < 5
            );
        }
        // A gap: what comes after it lies where it was heard.
        let later = begun + Duration::from_secs(5);
        let sounds: Vec<_> =
            (0..20).flat_map(|i| hearing.hears(&[0; 480], later + length(i * 480), 200).unwrap()).collect();
        assert!(sounds.iter().any(|sound| sound.at == later), "{sounds:?}");
    }

    #[test]
    fn it_tries_again_and_ends_when_it_is_dropped() {
        let (tell, told) = channel();
        let tries = Arc::new(AtomicU32::new(0));
        let count = tries.clone();
        let listens = move |wish: &Wish, _: &Hears| match count.fetch_add(1, SeqCst) {
            0 => Err(NoEar::None),
            1 => Err(NoEar::Off),
            _ => {
                while !wish.waits(Duration::from_secs(60)) {}
                Ok(())
            }
        };
        let hears = Box::new(move |heard: std::result::Result<Sound, NoEar>| tell.send(heard.err()).unwrap());
        let ear = Ear::with(hears, Duration::from_millis(5), listens);
        let soon = Duration::from_secs(5);
        assert_eq!(told.recv_timeout(soon), Ok(Some(NoEar::None)));
        assert_eq!(told.recv_timeout(soon), Ok(Some(NoEar::Off)));
        ear.shift(96);
        drop(ear);
        // The thread has ended, and with it what it would say.
        assert!(told.recv_timeout(soon).is_err());
        assert!(tries.load(SeqCst) <= 3);
    }

    /// Only looks: nothing is opened.
    #[test]
    fn windows_tells_the_name_of_the_chosen_one() {
        let (name, no) = chosen_ear();
        assert!(no != Some(NoEar::None) || name.is_none());
        assert!(name.is_some() || no.is_some(), "a microphone without a name");
    }

    #[test]
    fn what_windows_says_has_its_reason() {
        for (code, why) in [
            (ERROR_NOT_FOUND.to_hresult(), NoEar::None),
            (E_ACCESSDENIED, NoEar::Off),
            (AUDCLNT_E_DEVICE_IN_USE, NoEar::Taken),
            (E_FAIL, NoEar::Failed),
        ] {
            assert_eq!(NoEar::from(Error::from(code)), why);
        }
        let now = Instant::now();
        let (mut ticks, mut second) = (0, 0);
        unsafe {
            QueryPerformanceFrequency(&mut second).unwrap();
            QueryPerformanceCounter(&mut ticks).unwrap();
        }
        let time = (i128::from(ticks) * 10_000_000 / i128::from(second)) as u64;
        assert!(moment(time).unwrap().saturating_duration_since(now) < Duration::from_millis(2));
    }
}
