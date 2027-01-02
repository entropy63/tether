//! What the phone as a camera costs this PC in each size: `cargo run --release -p tether-win
//! --example camera-cost`. Encodes a moving test picture, and then, 30 times a second as in a
//! call, decodes it, runs it through the video processor, reads it back and sends it through a
//! pipe to a thread that copies it as an app's sample. No camera, no window, no phone, and
//! nothing is installed or kept. With `60` behind it: 60 times a second, up to 1080 lines.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    if let Err(e) = cost::run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod cost {
    use std::io::{Read, Write};
    use std::mem::ManuallyDrop;
    use std::os::windows::io::FromRawHandle;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    use tether_link::camera::bitrate;
    use windows::core::{Interface, Result, GUID};
    use windows::Win32::Foundation::{E_FAIL, FILETIME, HANDLE, HMODULE, RECT};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::Pipes::CreatePipe;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, GetProcessTimes, GetThreadTimes};
    use windows::Win32::System::Variant::VARIANT;

    /// Pictures a second.
    fn fps() -> u32 {
        static FPS: OnceLock<u32> = OnceLock::new();
        *FPS.get_or_init(|| if std::env::args().any(|word| word == "60") { 60 } else { 30 })
    }
    /// Pictures in a clip, played again and again: each clip begins with a key picture.
    const CLIP: usize = 60;
    const LENGTH: Duration = Duration::from_secs(6);

    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        cb: u32,
        faults: u32,
        peak_working_set: usize,
        working_set: usize,
        quota: [usize; 4],
        pagefile: usize,
        peak_pagefile: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn K32GetProcessMemoryInfo(process: HANDLE, memory: *mut Memory, size: u32) -> i32;
    }

    /// Working set and private memory, in MB.
    fn memory() -> (usize, usize) {
        let size = size_of::<Memory>() as u32;
        let mut memory = Memory { cb: size, ..Memory::default() };
        // SAFETY: a structure of the size that is given.
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut memory, size) };
        (memory.working_set >> 20, memory.pagefile >> 20)
    }

    fn sum(kernel: FILETIME, user: FILETIME) -> Duration {
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
    }

    fn of_process() -> Duration {
        let (mut a, mut b, mut kernel, mut user) = Default::default();
        // SAFETY: four times to fill.
        let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel, &mut user) };
        sum(kernel, user)
    }

    fn of_thread() -> Duration {
        let (mut a, mut b, mut kernel, mut user) = Default::default();
        // SAFETY: as above.
        let _ = unsafe { GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut kernel, &mut user) };
        sum(kernel, user)
    }

    /// Part of one processor core, in percent.
    fn share(used: Duration, over: Duration) -> f64 {
        used.as_secs_f64() * 100.0 / over.as_secs_f64()
    }

    fn pack(high: u32, low: u32) -> u64 {
        (u64::from(high) << 32) | u64::from(low)
    }

    fn video(subtype: &GUID, (width, height): (u32, u32)) -> Result<IMFMediaType> {
        // SAFETY: a new media type.
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, pack(fps(), 1))?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            Ok(t)
        }
    }

    fn sample(data: &[u8], number: i64) -> Result<IMFSample> {
        // SAFETY: a buffer of this length, filled while it is locked.
        unsafe {
            let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(number * 333_333)?;
            sample.SetSampleDuration(333_333)?;
            Ok(sample)
        }
    }

    enum Out {
        Sample(IMFSample),
        More,
        Changed,
    }

    fn output(transform: &IMFTransform) -> Result<Out> {
        // SAFETY: the sample and the events of the structure are taken out of it here.
        unsafe {
            let info = transform.GetOutputStreamInfo(0)?;
            let own = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
            let empty = if own {
                None
            } else {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize)?)?;
                Some(sample)
            };
            let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(empty), ..Default::default() }];
            let done = transform.ProcessOutput(0, &mut out, &mut 0);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            drop(ManuallyDrop::take(&mut out[0].pEvents));
            match done {
                Ok(()) => Ok(Out::Sample(sample.ok_or(E_FAIL)?)),
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(Out::More),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => Ok(Out::Changed),
                Err(e) => Err(e),
            }
        }
    }

    fn bytes(sample: &IMFSample) -> Result<Vec<u8>> {
        // SAFETY: read while it is locked.
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut from, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut from, None, Some(&mut length))?;
            let data = std::slice::from_raw_parts(from, length as usize).to_vec();
            buffer.Unlock()?;
            Ok(data)
        }
    }

    /// A picture like a room seen by a moving hand: shapes, and the noise of a small sensor.
    fn scene((width, height): (u32, u32), number: u32) -> Vec<u8> {
        let (w, h) = (width as usize, height as usize);
        let mut picture = vec![128; w * h * 3 / 2];
        let mut noise = 0x9E37_79B9u32 ^ number;
        for (y, row) in picture[..w * h].chunks_exact_mut(w).enumerate() {
            for (x, light) in row.iter_mut().enumerate() {
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let (x, y) = (x * 1280 / w + number as usize * 3, y * 720 / h + number as usize);
                let shape = 60 + (x / 40 * 37 + y / 30 * 53) % 120 + (x ^ y) % 16;
                *light = (shape + (noise % 7) as usize) as u8;
            }
        }
        for (i, pair) in picture[w * h..].as_chunks_mut::<2>().0.iter_mut().enumerate() {
            pair[0] = 108 + (i % w / 97 % 40) as u8;
            pair[1] = 148 - (i / w / 31 % 40) as u8;
        }
        picture
    }

    /// H.264 by Windows' own encoder.
    fn clip(size: (u32, u32)) -> Result<Vec<Vec<u8>>> {
        let most = bitrate(size.1 as u16);
        // SAFETY: COM calls in the order Media Foundation asks.
        unsafe {
            let encoder: IMFTransform = CoCreateInstance(&CMSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let codec: ICodecAPI = encoder.cast()?;
            codec.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true))?;
            codec.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32))?;
            codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(CLIP as u32))?;
            let out = video(&MFVideoFormat_H264, size)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, most)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
            encoder.SetOutputType(0, &out, 0)?;
            encoder.SetInputType(0, &video(&MFVideoFormat_NV12, size)?, 0)?;
            encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            let mut clip = Vec::new();
            for number in 0..CLIP as u32 {
                encoder.ProcessInput(0, &sample(&scene(size, number), number.into())?, 0)?;
                while let Out::Sample(done) = output(&encoder)? {
                    clip.push(bytes(&done)?);
                }
            }
            Ok(clip)
        }
    }

    struct Card {
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        manager: IMFDXGIDeviceManager,
    }

    fn card() -> Result<Card> {
        // SAFETY: every out-pointer is looked at before use.
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device: ID3D11Device = device.ok_or(E_FAIL)?;
            let _ = device.cast::<ID3D10Multithread>()?.SetMultithreadProtected(true);
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager: IMFDXGIDeviceManager = manager.ok_or(E_FAIL)?;
            manager.ResetDevice(&device, token)?;
            Ok(Card { device, context: context.ok_or(E_FAIL)?, manager })
        }
    }

    fn decoder(size: (u32, u32), card: Option<&Card>) -> Result<IMFTransform> {
        // SAFETY: as in `clip`.
        unsafe {
            let decoder: IMFTransform = CoCreateInstance(&CMSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            decoder.GetAttributes()?.SetUINT32(&CODECAPI_AVLowLatencyMode, 1)?;
            if let Some(card) = card {
                decoder.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, card.manager.as_raw() as usize)?;
            }
            decoder.SetInputType(0, &video(&MFVideoFormat_H264, size)?, 0)?;
            choose(&decoder)?;
            decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(decoder)
        }
    }

    fn choose(decoder: &IMFTransform) -> Result<()> {
        // SAFETY: a type the decoder itself offers.
        unsafe {
            for i in 0.. {
                let offered = decoder.GetOutputAvailableType(0, i)?;
                if offered.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    return decoder.SetOutputType(0, &offered, 0);
                }
            }
        }
        Err(E_FAIL.into())
    }

    /// The video processor and the way back into ordinary memory.
    struct Turn {
        size: (u32, u32),
        device: ID3D11VideoDevice,
        video: ID3D11VideoContext,
        enumerator: ID3D11VideoProcessorEnumerator,
        processor: ID3D11VideoProcessor,
        picture: ID3D11Texture2D,
        view: ID3D11VideoProcessorOutputView,
        staging: ID3D11Texture2D,
    }

    impl Turn {
        fn new(card: &Card, (width, height): (u32, u32)) -> Result<Self> {
            let rate = DXGI_RATIONAL { Numerator: fps(), Denominator: 1 };
            let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: width,
                InputHeight: height,
                OutputFrameRate: rate,
                OutputWidth: width,
                OutputHeight: height,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            };
            let mut desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let out = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
            };
            // SAFETY: COM calls with complete descriptions; every out-pointer is checked.
            unsafe {
                let (device, video): (ID3D11VideoDevice, ID3D11VideoContext) =
                    (card.device.cast()?, card.context.cast()?);
                let enumerator = device.CreateVideoProcessorEnumerator(&content)?;
                let processor = device.CreateVideoProcessor(&enumerator, 0)?;
                video.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
                let whole = RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 };
                // The decoder's own pictures are a little higher.
                video.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&whole));
                let (mut picture, mut view, mut staging) = (None, None, None);
                card.device.CreateTexture2D(&desc, None, Some(&mut picture))?;
                let picture: ID3D11Texture2D = picture.ok_or(E_FAIL)?;
                device.CreateVideoProcessorOutputView(&picture, &enumerator, &out, Some(&mut view))?;
                desc.Usage = D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                card.device.CreateTexture2D(&desc, None, Some(&mut staging))?;
                let (view, staging) = (view.ok_or(E_FAIL)?, staging.ok_or(E_FAIL)?);
                Ok(Self { size: (width, height), device, video, enumerator, processor, picture, view, staging })
            }
        }

        fn run(&self, card: &Card, from: &IMFSample, to: &mut [u8]) -> Result<()> {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            // SAFETY: the texture of the decoder lives as long as its sample; rows are copied
            // within the mapped picture, whose colour starts after `h` rows.
            unsafe {
                let buffer: IMFDXGIBuffer = from.GetBufferByIndex(0)?.cast()?;
                let mut texture: Option<ID3D11Texture2D> = None;
                buffer.GetResource(&ID3D11Texture2D::IID, &mut texture as *mut _ as *mut _)?;
                let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    FourCC: 0,
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: buffer.GetSubresourceIndex()? },
                    },
                };
                let mut input = None;
                let texture = texture.ok_or(E_FAIL)?;
                self.device.CreateVideoProcessorInputView(&texture, &self.enumerator, &desc, Some(&mut input))?;
                let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                    Enable: true.into(),
                    pInputSurface: ManuallyDrop::new(input),
                    ..Default::default()
                };
                let done = self.video.VideoProcessorBlt(&self.processor, &self.view, 0, std::slice::from_ref(&stream));
                ManuallyDrop::drop(&mut stream.pInputSurface);
                done?;
                card.context.CopyResource(&self.staging, &self.picture);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                card.context.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let pixels = mapped.pData as *const u8;
                for (row, to) in to.chunks_exact_mut(w).enumerate().take(h * 3 / 2) {
                    std::ptr::copy_nonoverlapping(pixels.add(row * mapped.RowPitch as usize), to.as_mut_ptr(), w);
                }
                card.context.Unmap(&self.staging, 0);
            }
            Ok(())
        }
    }

    /// Decode the clip for a while, a picture every `pace` or as fast as it goes, until each is
    /// finished in ordinary memory.
    fn play(size: (u32, u32), clip: &[Vec<u8>], hard: bool, pace: Option<Duration>) -> Result<()> {
        let card = if hard { Some(card()?) } else { None };
        let decoder = decoder(size, card.as_ref())?;
        let turn = card.as_ref().map(|card| Turn::new(card, size)).transpose()?;
        let mut picture = vec![0; (size.0 * size.1 * 3 / 2) as usize];
        let (mut number, mut shown, mut longest) = (0i64, 0u32, Duration::ZERO);
        let (start, used) = (Instant::now(), of_process());
        while start.elapsed() < LENGTH {
            let began = Instant::now();
            let data = &clip[number as usize % clip.len()];
            // SAFETY: a whole sample for the only input.
            unsafe { decoder.ProcessInput(0, &sample(data, number)?, 0)? };
            number += 1;
            loop {
                match output(&decoder)? {
                    Out::More => break,
                    Out::Changed => choose(&decoder)?,
                    Out::Sample(done) => {
                        match (&card, &turn) {
                            (Some(card), Some(turn)) => turn.run(card, &done, &mut picture)?,
                            _ => {
                                let all = bytes(&done)?;
                                let length = picture.len().min(all.len());
                                picture[..length].copy_from_slice(&all[..length]);
                            }
                        }
                        shown += 1;
                    }
                }
            }
            longest = if number > 5 { longest.max(began.elapsed()) } else { longest };
            if let Some(pace) = pace {
                std::thread::sleep((pace * number as u32).saturating_sub(start.elapsed()));
            }
        }
        let (took, used) = (start.elapsed(), of_process() - used);
        let (set, private) = memory();
        println!(
            "  {} {}: {:5.1} pictures/s, longest {:5.1} ms, {:5.1} % of a core, memory {set} MB ({private} private)",
            if hard { "graphics card" } else { "processor    " },
            if pace.is_some() { "as in a call " } else { "without pause" },
            f64::from(shown) / took.as_secs_f64(),
            longest.as_secs_f64() * 1000.0,
            share(used, took),
        );
        Ok(())
    }

    /// One thread writes finished pictures, another reads them into its own memory and copies
    /// them as the camera part does for an app.
    fn pipe((width, height): (u32, u32), yuy2: bool) -> Result<()> {
        let (w, h) = (width as usize, height as usize);
        let length = w * h * 3 / 2;
        let (mut out, mut into) = (HANDLE::default(), HANDLE::default());
        // SAFETY: two new handles, each owned by one file from here on.
        let (mut out, mut into) = unsafe {
            CreatePipe(&mut out, &mut into, None, 0)?;
            (std::fs::File::from_raw_handle(out.0), std::fs::File::from_raw_handle(into.0))
        };
        let reader = std::thread::spawn(move || {
            let (mut picture, mut to) = (vec![0; length], vec![0u8; if yuy2 { w * h * 2 } else { length }]);
            let (mut many, mut longest) = (0u32, Duration::ZERO);
            while out.read_exact(&mut picture).is_ok() {
                let began = Instant::now();
                if yuy2 {
                    let (light, colour) = picture.split_at(w * h);
                    for (y, (light, to)) in light.chunks_exact(w).zip(to.chunks_exact_mut(w * 2)).enumerate() {
                        let colour = colour[y / 2 * w..][..w].as_chunks::<2>().0;
                        for ((to, l), c) in to.as_chunks_mut().0.iter_mut().zip(light.as_chunks::<2>().0).zip(colour) {
                            *to = [l[0], c[0], l[1], c[1]];
                        }
                    }
                } else {
                    to.copy_from_slice(&picture);
                }
                many += 1;
                longest = longest.max(began.elapsed());
            }
            std::hint::black_box(&to);
            (of_thread(), many, longest)
        });
        let picture = vec![77; length];
        let (start, mut number, mut longest) = (Instant::now(), 0, Duration::ZERO);
        let used = of_thread();
        while start.elapsed() < LENGTH / 2 {
            let began = Instant::now();
            if into.write_all(&picture).is_err() {
                break;
            }
            longest = longest.max(began.elapsed());
            number += 1;
            std::thread::sleep((Duration::from_secs(1) / fps() * number).saturating_sub(start.elapsed()));
        }
        let used = of_thread() - used;
        let took = start.elapsed();
        drop(into);
        let (read, many, copy) = reader.join().unwrap_or_default();
        println!(
            "  pipe {}: {:4.0} MB/s, {many} pictures, longest {:4.1} ms, Tether {:4.1} %, camera part {:4.1} % of a core, \
             its copy {:4.1} ms at most",
            if yuy2 { "YUY2" } else { "NV12" },
            f64::from(many) * length as f64 / took.as_secs_f64() / 1e6,
            longest.as_secs_f64() * 1000.0,
            share(used, took),
            share(read, took),
            copy.as_secs_f64() * 1000.0,
        );
        Ok(())
    }

    pub fn run() -> Result<()> {
        // SAFETY: once, before anything else of them.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        }
        let pace = Some(Duration::from_secs(1) / fps());
        for height in [720u32, 1080, 1440, 2160].into_iter().filter(|height| fps() == 30 || *height <= 1080) {
            let size = (height / 9 * 16, height);
            let clip = clip(size)?;
            let (largest, all) =
                (clip.iter().map(Vec::len).max().unwrap_or(0), clip.iter().map(Vec::len).sum::<usize>());
            println!(
                "{}x{}: {} pictures, largest {} KB, {:.1} Mbit/s",
                size.0,
                size.1,
                clip.len(),
                largest >> 10,
                all as f64 * 8.0 * f64::from(fps()) / clip.len() as f64 / 1e6
            );
            for (hard, pace) in [(true, pace), (true, None), (false, pace), (false, None)] {
                if let Err(e) = play(size, &clip, hard, pace) {
                    println!("  {} cannot: {e}", if hard { "graphics card" } else { "processor" });
                }
            }
            pipe(size, false)?;
            pipe(size, true)?;
        }
        Ok(())
    }
}
