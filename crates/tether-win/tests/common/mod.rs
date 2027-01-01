//! For the tests of the camera: video as a phone sends it, and the app's end of the pipe. Not every
//! test needs all of it.
#![allow(dead_code)]

use std::fs::File;
use std::io::Read;
use std::mem::ManuallyDrop;
use std::os::windows::io::FromRawHandle;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use tether_frames::{Head, Size, HEAD, PIPE_PREFIX};
use tether_win::camera::Address;
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VARIANT;

/// The rights the camera part asks for.
const RIGHTS: u32 = 0x0012_0083;

fn kind(subtype: &windows::core::GUID, size: Size) -> Result<IMFMediaType> {
    // SAFETY: a new media type.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, (size.width() as u64) << 32 | size.height() as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, (30 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        Ok(t)
    }
}

/// H.264 by Windows' own encoder on the processor: the first picture stands on its own, and each
/// gives one of the video.
pub fn clip(size: Size, bitrate: u32, pictures: impl Iterator<Item = Vec<u8>>) -> Vec<Vec<u8>> {
    let made = || -> Result<Vec<Vec<u8>>> {
        // SAFETY: COM calls in the order Media Foundation asks; buffers are locked while used.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let encoder: IMFTransform = CoCreateInstance(&CMSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let codec: ICodecAPI = encoder.cast()?;
            codec.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true))?;
            codec.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32))?;
            codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(1000u32))?;
            let out = kind(&MFVideoFormat_H264, size)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
            encoder.SetOutputType(0, &out, 0)?;
            encoder.SetInputType(0, &kind(&MFVideoFormat_NV12, size)?, 0)?;
            encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            let mut clip = Vec::new();
            for (number, picture) in pictures.enumerate() {
                let buffer = MFCreateMemoryBuffer(picture.len() as u32)?;
                let mut to = std::ptr::null_mut();
                buffer.Lock(&mut to, None, None)?;
                std::ptr::copy_nonoverlapping(picture.as_ptr(), to, picture.len());
                buffer.Unlock()?;
                buffer.SetCurrentLength(picture.len() as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(number as i64 * 333_333)?;
                sample.SetSampleDuration(333_333)?;
                encoder.ProcessInput(0, &sample, 0)?;
                while let Some(done) = output(&encoder)? {
                    clip.push(done);
                }
            }
            Ok(clip)
        }
    };
    made().expect("Windows' own encoder")
}

unsafe fn output(encoder: &IMFTransform) -> Result<Option<Vec<u8>>> {
    let sample = MFCreateSample()?;
    sample.AddBuffer(&MFCreateMemoryBuffer(encoder.GetOutputStreamInfo(0)?.cbSize)?)?;
    let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(Some(sample)), ..Default::default() }];
    let done = encoder.ProcessOutput(0, &mut out, &mut 0);
    let sample = ManuallyDrop::take(&mut out[0].pSample);
    drop(ManuallyDrop::take(&mut out[0].pEvents));
    match done {
        Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
        other => other?,
    }
    let buffer = sample.ok_or(E_FAIL)?.ConvertToContiguousBuffer()?;
    let (mut from, mut length) = (std::ptr::null_mut(), 0);
    buffer.Lock(&mut from, None, Some(&mut length))?;
    let data = std::slice::from_raw_parts(from, length as usize).to_vec();
    buffer.Unlock()?;
    Ok(Some(data))
}

/// The pipe as the camera part opens it, but for a waiting client: simpler to read from.
pub fn client(address: &Address) -> File {
    let name = HSTRING::from(format!("{PIPE_PREFIX}{}", address.suffix));
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let how = SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        match unsafe { CreateFileW(&name, RIGHTS, FILE_SHARE_NONE, None, OPEN_EXISTING, how, None) } {
            Ok(handle) => return unsafe { File::from_raw_handle(handle.0) },
            // Between two callers there is a moment without a free instance.
            Err(e) => assert!(Instant::now() < until, "{e}"),
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// What comes through the pipe.
pub struct Came {
    pub at: Instant,
    /// `None`: only "still here".
    pub picture: Option<Vec<u8>>,
}

/// Everything that comes until the pipe ends, read on a thread of its own as an app does.
pub fn watch(mut pipe: File, size: Size) -> Receiver<Came> {
    let (to, from) = channel();
    std::thread::spawn(move || loop {
        let mut head = [0; HEAD];
        if pipe.read_exact(&mut head).is_err() {
            return;
        }
        let head = Head::from_bytes(&head, size).expect("another size than was asked");
        let mut picture = vec![0; head.length as usize];
        if pipe.read_exact(&mut picture).is_err() {
            return;
        }
        let came = Came { at: Instant::now(), picture: (head.length > 0).then_some(picture) };
        if to.send(came).is_err() {
            return;
        }
    });
    from
}

/// How much two pictures differ for each point, in light.
pub fn apart(a: &[u8], b: &[u8], size: Size) -> f64 {
    let light = size.width() * size.height();
    let sum: u64 = a[..light].iter().zip(&b[..light]).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    sum as f64 / light as f64
}
