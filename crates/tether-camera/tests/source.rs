//! The camera part as Windows would use it, but inside this process: nothing is
//! registered, no camera is made, and Tether is a pipe of the test itself.
#![cfg(windows)]

mod common;

use std::thread;
use std::time::{Duration, Instant};

use common::*;
use tether_camera::{source, DllGetClassObject, ATTR_MOST, ATTR_OWNER, ATTR_PIPE, ATTR_RATE, CLSID_TETHER_CAMERA};
use tether_frames::{own_words, put, test_picture, Ask, Format, Head, Kind, Offer, Size, FAST, FPS};
use windows::core::{IUnknown, Interface, GUID, HSTRING};
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_INVALIDARG};
use windows::Win32::Media::KernelStreaming::KSCAMERAPROFILE_Legacy;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::IClassFactory;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

#[test]
fn the_factory_makes_only_our_class() {
    ready();
    unsafe {
        let mut out = std::ptr::null_mut();
        assert_eq!(DllGetClassObject(&ATTR_PIPE, &IClassFactory::IID, &mut out), CLASS_E_CLASSNOTAVAILABLE);
        assert!(out.is_null());
        let factory = factory();
        let activate: IMFActivate = factory.CreateInstance(None).unwrap();
        // It is made to be asked again: the same source each time.
        let first: IMFMediaSource = activate.ActivateObject().unwrap();
        let second: IMFMediaSourceEx = activate.ActivateObject().unwrap();
        assert_eq!(first, second.cast::<IMFMediaSource>().unwrap());
        first.Shutdown().unwrap();
        let third: IMFMediaSource = activate.ActivateObject().unwrap();
        assert_ne!(first, third);
        third.Shutdown().unwrap();
        assert_eq!(code(factory.CreateInstance::<_, IMFActivate>(&activate)), CLASS_E_NOAGGREGATION);
    }
}

#[test]
fn it_offers_what_it_was_told() {
    ready();
    let source = source(&new_name(), &owner(), ALL).unwrap();
    unsafe {
        let handler = media_types(&source.CreatePresentationDescriptor().unwrap());
        assert_eq!(handler.GetMediaTypeCount().unwrap(), 10);
        let wanted = [
            (MFVideoFormat_NV12, 1280, 720),
            (MFVideoFormat_NV12, 640, 360),
            (MFVideoFormat_NV12, 960, 540),
            (MFVideoFormat_NV12, 1920, 1080),
            (MFVideoFormat_NV12, 2560, 1440),
            (MFVideoFormat_NV12, 3840, 2160),
            (MFVideoFormat_YUY2, 1280, 720),
            (MFVideoFormat_YUY2, 640, 360),
            (MFVideoFormat_YUY2, 960, 540),
            (MFVideoFormat_YUY2, 1920, 1080),
        ];
        for (i, (format, width, height)) in wanted.into_iter().enumerate() {
            let kind = handler.GetMediaTypeByIndex(i as u32).unwrap();
            assert_eq!(kind.GetGUID(&MF_MT_MAJOR_TYPE).unwrap(), MFMediaType_Video);
            assert_eq!(kind.GetGUID(&MF_MT_SUBTYPE).unwrap(), format, "{i}");
            assert_eq!(kind.GetUINT64(&MF_MT_FRAME_SIZE).unwrap(), width << 32 | height, "{i}");
            assert_eq!(kind.GetUINT64(&MF_MT_FRAME_RATE).unwrap(), 30 << 32 | 1, "{i}");
            let bits = if format == MFVideoFormat_NV12 { 12 } else { 16 };
            assert_eq!(u64::from(kind.GetUINT32(&MF_MT_AVG_BITRATE).unwrap()), width * height * bits * 30, "{i}");
        }
        let current = handler.GetCurrentMediaType().unwrap();
        assert_eq!(current.GetGUID(&MF_MT_SUBTYPE).unwrap(), MFVideoFormat_NV12);
        assert_eq!(current.GetUINT64(&MF_MT_FRAME_SIZE).unwrap(), 1280 << 32 | 720);
        source.Shutdown().unwrap();
    }
}

/// The largest size comes with the settings; what was not offered is not given.
#[test]
fn a_size_that_was_not_offered_is_refused() {
    ready();
    // Nothing said, no size of ours, and two that are.
    for (most, count) in [(None, 6), (Some(4320), 6), (Some(720), 6), (Some(1440), 9)] {
        unsafe {
            let activate: IMFActivate = factory().CreateInstance(None).unwrap();
            activate.SetString(&ATTR_PIPE, &HSTRING::from(new_name())).unwrap();
            activate.SetString(&ATTR_OWNER, &HSTRING::from(owner())).unwrap();
            if let Some(most) = most {
                activate.SetUINT32(&ATTR_MOST, most).unwrap();
            }
            let source: IMFMediaSourceEx = activate.ActivateObject().unwrap();
            assert_eq!(code(source.GetSourceAttributes().unwrap().GetUINT32(&ATTR_MOST)), MF_E_ATTRIBUTENOTFOUND);
            let descriptor = source.CreatePresentationDescriptor().unwrap();
            let handler = media_types(&descriptor);
            assert_eq!(handler.GetMediaTypeCount().unwrap(), count, "{most:?}");
            // The app's own idea of a format.
            for (format, width, height) in [(MFVideoFormat_NV12, 3840, 2160), (MFVideoFormat_YUY2, 2560, 1440)] {
                let own = MFCreateMediaType().unwrap();
                handler.GetMediaTypeByIndex(0).unwrap().CopyAllItems(&own).unwrap();
                own.SetGUID(&MF_MT_SUBTYPE, &format).unwrap();
                own.SetUINT64(&MF_MT_FRAME_SIZE, width << 32 | height).unwrap();
                handler.SetCurrentMediaType(&own).unwrap();
                let begun = source.Start(&descriptor, &GUID::zeroed(), &PROPVARIANT::default());
                assert_eq!(code(begun), MF_E_INVALIDMEDIATYPE, "{most:?}");
            }
            source.Shutdown().unwrap();
        }
    }
}

/// 60 first for each size that has it, and only if Tether says so: see `Offer`.
#[test]
fn sixty_is_offered_when_tether_says_so() {
    ready();
    for (rate, fast) in [(None, false), (Some(60), true), (Some(30), false), (Some(61), false), (Some(0), false)] {
        unsafe {
            let activate: IMFActivate = factory().CreateInstance(None).unwrap();
            activate.SetUINT32(&ATTR_MOST, 1440).unwrap();
            if let Some(rate) = rate {
                activate.SetUINT32(&ATTR_RATE, rate).unwrap();
            }
            let source: IMFMediaSourceEx = activate.ActivateObject().unwrap();
            assert_eq!(code(source.GetSourceAttributes().unwrap().GetUINT32(&ATTR_RATE)), MF_E_ATTRIBUTENOTFOUND);
            let handler = media_types(&source.CreatePresentationDescriptor().unwrap());
            let wanted = Offer { most: Size::P1440, fast }.formats();
            assert_eq!(handler.GetMediaTypeCount().unwrap(), wanted.len() as u32, "{rate:?}");
            for (i, format) in wanted.into_iter().enumerate() {
                let kind = handler.GetMediaTypeByIndex(i as u32).unwrap();
                let (w, h, fps) = (format.size.width() as u64, format.size.height() as u64, u64::from(format.fps));
                assert_eq!(kind.GetUINT64(&MF_MT_FRAME_SIZE).unwrap(), w << 32 | h, "{i}");
                assert_eq!(kind.GetUINT64(&MF_MT_FRAME_RATE).unwrap(), fps << 32 | 1, "{i}");
                let bits = if format.kind == Kind::Nv12 { 12 } else { 16 };
                assert_eq!(u64::from(kind.GetUINT32(&MF_MT_AVG_BITRATE).unwrap()), w * h * bits * fps, "{i}");
            }
            source.Shutdown().unwrap();
        }
    }
}

/// An app, or Windows for it, may write the rate in its own way. What it asks is never more than
/// was offered.
#[test]
fn an_apps_own_idea_of_a_rate() {
    ready();
    for (offer, (w, h), rate, fps) in [
        (FAST_ALL, (1280, 720), (60_000, 1_001), FAST),
        (FAST_ALL, (1280, 720), (30_000, 1_001), FPS),
        (FAST_ALL, (1280, 720), (15, 1), FPS),
        (FAST_ALL, (2560, 1440), (60, 1), FPS),
        (ALL, (1280, 720), (60, 1), FPS),
    ] {
        let name = new_name();
        let pretend = Pretend::new(&name);
        let source = source(&name, &owner(), offer).unwrap();
        unsafe {
            let descriptor = source.CreatePresentationDescriptor().unwrap();
            let handler = media_types(&descriptor);
            let own = MFCreateMediaType().unwrap();
            handler.GetMediaTypeByIndex(0).unwrap().CopyAllItems(&own).unwrap();
            own.SetUINT64(&MF_MT_FRAME_SIZE, w << 32 | h).unwrap();
            own.SetUINT64(&MF_MT_FRAME_RATE, rate.0 << 32 | rate.1).unwrap();
            handler.SetCurrentMediaType(&own).unwrap();
            source.Start(&descriptor, &GUID::zeroed(), &PROPVARIANT::default()).unwrap();
            assert!(pretend.connected(LONG));
            assert_eq!(pretend.ask(), Ask { size: Size::of(w as u32, h as u32).unwrap(), fps }, "{rate:?}");
            source.Shutdown().unwrap();
        }
    }
}

#[test]
fn looking_at_it_opens_nothing() {
    ready();
    let name = new_name();
    let pretend = Pretend::new(&name);
    unsafe {
        let activate: IMFActivate = factory().CreateInstance(None).unwrap();
        activate.SetString(&ATTR_PIPE, &HSTRING::from(&name)).unwrap();
        activate.SetString(&ATTR_OWNER, &HSTRING::from(owner())).unwrap();
        assert_eq!(activate.GetCount().unwrap(), 2);
        let source: IMFMediaSourceEx = activate.ActivateObject().unwrap();
        source.GetSourceAttributes().unwrap();
        let stream = source.GetStreamAttributes(0).unwrap();
        assert_eq!(stream.GetUINT32(&MF_DEVICESTREAM_FRAMESERVER_SHARED).unwrap(), 1);
        assert_eq!(code(source.GetStreamAttributes(1)), MF_E_INVALIDSTREAMNUMBER);
        media_types(&source.CreatePresentationDescriptor().unwrap());
        assert!(!pretend.connected(Duration::from_millis(500)));

        // And the settings do arrive: started, it comes to this pipe.
        start(&source.cast().unwrap(), 0).unwrap();
        assert!(pretend.connected(LONG));
        assert_eq!(pretend.ask(), Ask { size: P720, fps: FPS });
        source.Shutdown().unwrap();
    }
}

#[test]
fn what_windows_gave_is_found_at_the_source() {
    ready();
    unsafe {
        let activate: IMFActivate = factory().CreateInstance(None).unwrap();
        activate.SetString(&ATTR_PIPE, &HSTRING::from(new_name())).unwrap();
        activate.SetString(&ATTR_OWNER, &HSTRING::from(owner())).unwrap();
        // What the camera service puts there: a name for the camera, for one.
        let link = MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK;
        activate.SetString(&link, &HSTRING::from("a link")).unwrap();
        activate.SetUINT32(&CLSID_TETHER_CAMERA, 7).unwrap();
        let source: IMFMediaSourceEx = activate.ActivateObject().unwrap();
        let store = source.GetSourceAttributes().unwrap();
        assert_eq!(store.GetStringLength(&link).unwrap(), 6);
        assert_eq!(store.GetUINT32(&CLSID_TETHER_CAMERA).unwrap(), 7);
        // Ours are for the camera part alone; any app can read these.
        assert_eq!(code(store.GetStringLength(&ATTR_PIPE)), MF_E_ATTRIBUTENOTFOUND);
        assert_eq!(code(store.GetStringLength(&ATTR_OWNER)), MF_E_ATTRIBUTENOTFOUND);
        // They stay where they were, for a second source.
        assert_eq!(activate.GetCount().unwrap(), 4);
        // And it is the store itself: Windows keeps things there.
        store.SetUINT32(&ATTR_PIPE, 1).unwrap();
        assert_eq!(source.GetSourceAttributes().unwrap().GetUINT32(&ATTR_PIPE).unwrap(), 1);
        source.Shutdown().unwrap();
    }
}

/// Microsoft: a camera that names its profiles must have this one, for apps that ask for none.
#[test]
fn its_one_profile_has_all_formats() {
    ready();
    for (offer, count) in [(SMALL, 6), (FAST_ALL, 18)] {
        let source = source("", "", offer).unwrap();
        unsafe {
            let store = source.cast::<IMFMediaSourceEx>().unwrap().GetSourceAttributes().unwrap();
            let profiles: IMFSensorProfileCollection =
                store.GetUnknown(&MF_DEVICEMFT_SENSORPROFILE_COLLECTION).unwrap();
            assert_eq!(profiles.GetProfileCount(), 1);
            let profile = profiles.GetProfile(0).unwrap();
            let mut id = SENSORPROFILEID::default();
            profile.GetProfileId(&mut id).unwrap();
            assert_eq!(id.Type, KSCAMERAPROFILE_Legacy);
            let types = media_types(&source.CreatePresentationDescriptor().unwrap());
            assert_eq!(types.GetMediaTypeCount().unwrap(), count);
            for i in 0..count {
                let kind = types.GetMediaTypeByIndex(i).unwrap();
                assert!(profile.IsMediaTypeSupported(0, &kind).unwrap().as_bool(), "{i}");
            }
            source.Shutdown().unwrap();
        }
    }
}

#[test]
fn start_says_what_microsoft_asks() {
    ready();
    let source = source("", "", SMALL).unwrap();
    start(&source, 0).unwrap();
    assert_eq!(events(&source, 1), [MESourceStarted]);
    let new = event(&source, LONG).unwrap();
    assert_eq!(unsafe { new.GetType().unwrap() }, MENewStream.0 as u32);
    let stream: IMFMediaStream2 = unknown(&new).cast().unwrap();
    unsafe {
        assert_eq!(stream.GetMediaSource().unwrap(), source);
        assert_eq!(stream.GetStreamState().unwrap(), MF_STREAM_STATE_RUNNING);
        source.Stop().unwrap();
        assert_eq!(stream.GetStreamState().unwrap(), MF_STREAM_STATE_STOPPED);
    }
    start(&source, 0).unwrap();
    assert_eq!(events(&source, 3), [MESourceStopped, MESourceStarted, MEUpdatedStream]);
    assert_eq!(events(&stream, 3), [MEStreamStarted, MEStreamStopped, MEStreamStarted]);
    unsafe { source.Shutdown().unwrap() };
}

#[test]
fn odd_calls_are_refused() {
    ready();
    let source = source(&new_name(), &owner(), SMALL).unwrap();
    let nowhere = PROPVARIANT::default();
    unsafe {
        assert_eq!(code(source.Start(None, &GUID::zeroed(), &nowhere)), E_INVALIDARG);
        let descriptor = source.CreatePresentationDescriptor().unwrap();
        assert_eq!(code(source.Start(&descriptor, &ATTR_PIPE, &nowhere)), MF_E_UNSUPPORTED_TIME_FORMAT);
        assert_eq!(code(source.Pause()), MF_E_INVALID_STATE_TRANSITION);

        start(&source, 0).unwrap();
        assert_eq!(events(&source, 1), [MESourceStarted]);
        let stream: IMFMediaStream2 = unknown(&event(&source, LONG).unwrap()).cast().unwrap();
        source.Stop().unwrap();
        assert_eq!(code(stream.RequestSample(None)), MF_E_INVALIDREQUEST);
        assert_eq!(code(stream.SetStreamState(MF_STREAM_STATE_PAUSED)), MF_E_INVALID_STATE_TRANSITION);
        assert_eq!(code(stream.SetStreamState(MF_STREAM_STATE(7))), MF_E_INVALID_STATE_TRANSITION);

        source.Shutdown().unwrap();
        for after in [
            code(source.Shutdown()),
            code(source.Stop()),
            code(source.CreatePresentationDescriptor()),
            code(source.GetCharacteristics()),
            code(source.Start(&descriptor, &GUID::zeroed(), &nowhere)),
            code(source.GetEvent(MF_EVENT_FLAG_NO_WAIT)),
            code(stream.RequestSample(None)),
            code(stream.GetEvent(MF_EVENT_FLAG_NO_WAIT)),
            code(stream.GetMediaSource()),
            code(stream.SetStreamState(MF_STREAM_STATE_RUNNING)),
        ] {
            assert_eq!(after, MF_E_SHUTDOWN);
        }
    }
}

#[test]
fn pictures_come_through_with_their_token() {
    // The list with 60 has all of the other one in it.
    for (format, Format { kind, size, fps }) in FAST_ALL.formats().into_iter().enumerate() {
        let name = new_name();
        let pretend = Pretend::new(&name);
        let open = open_of(FAST_ALL, &name, format as u32);
        assert!(pretend.connected(LONG));
        assert_eq!(pretend.ask(), Ask { size, fps });

        // Any object can be a token; the request comes before the picture.
        let token: IUnknown = unsafe { MFCreateSample().unwrap().cast().unwrap() };
        unsafe { open.stream.RequestSample(&token).unwrap() };
        pretend.send_picture(size, 1);
        let sample = open.sample();
        let row = size.width() * if kind == Kind::Nv12 { 1 } else { 2 };
        let mut wanted = vec![0; if kind == Kind::Nv12 { size.nv12() } else { row * size.height() }];
        assert!(put(kind, size, &test_picture(size, 1), &mut wanted, row));
        assert!(bytes(&sample) == wanted, "{format}");
        unsafe {
            assert_eq!(sample.GetUnknown::<IUnknown>(&MFSampleExtension_Token).unwrap(), token);
            assert_eq!(sample.GetSampleDuration().unwrap(), if fps == FAST { 166_666 } else { 333_333 });
        }
        // One answer to one request.
        assert!(event(&open.stream, Duration::from_millis(100)).is_none());
    }
}

#[test]
fn without_tether_it_says_so() {
    let begin = Instant::now();
    let open = open(&new_name(), 0);
    let words = own_words(P720);
    let mut at = Vec::new();
    for _ in 0..7 {
        open.request();
    }
    for _ in 0..7 {
        assert!(bytes(&open.sample()) == words);
        at.push(Instant::now());
    }
    // At once: nobody is there who could still send a first picture.
    assert!(at[0] - begin < Duration::from_millis(1_500), "{:?}", at[0] - begin);
    let mut gaps: Vec<Duration> = at.windows(2).map(|two| two[1] - two[0]).collect();
    gaps.sort();
    // The middle one: another program can hold up a single picture.
    let middle = gaps[gaps.len() / 2];
    assert!((Duration::from_millis(25)..Duration::from_millis(60)).contains(&middle), "{gaps:?}");
}

#[test]
fn the_pipe_breaks_and_pictures_go_on() {
    let name = new_name();
    let first = Pretend::new(&name);
    let open = open(&name, 0);
    assert!(first.connected(LONG));
    first.ask();
    first.send_picture(P720, 1);
    open.until(&test_picture(P720, 1));
    first.send_picture(P720, 2);
    let last = test_picture(P720, 2);
    open.until(&last);
    drop(first);

    // The last picture stands until `QUIET` has passed, then there are words.
    let broke = Instant::now();
    let words = own_words(P720);
    loop {
        let picture = open.picture();
        if picture == words {
            break;
        }
        assert!(picture == last, "neither the last picture nor words");
        assert!(broke.elapsed() < LONG);
    }
    assert!(broke.elapsed() > Duration::from_millis(2_500), "{:?}", broke.elapsed());

    let second = Pretend::meet(&name);
    // Only "still here": the old picture must not come back.
    second.send(&Head::beat(P720).to_bytes()).unwrap();
    thread::sleep(Duration::from_millis(50));
    assert!(open.picture() == words && open.picture() == words);
    second.send_picture(P720, 9);
    open.until(&test_picture(P720, 9));
}

#[test]
fn a_silent_tether_is_waited_for_at_first() {
    let name = new_name();
    let pretend = Pretend::new(&name);
    let open = open(&name, 0);
    assert!(pretend.connected(LONG));
    pretend.ask();
    let asked = Instant::now();
    assert!(open.picture() == own_words(P720));
    assert!(asked.elapsed() > Duration::from_millis(2_500), "{:?}", asked.elapsed());
}

#[test]
fn odd_bytes_close_the_pipe() {
    let name = new_name();
    let pretend = Pretend::new(&name);
    let _open = open(&name, 0);
    assert!(pretend.connected(LONG));
    pretend.ask();

    let mut long = Head::picture(P720, 1).to_bytes();
    long[8..12].copy_from_slice(&1_382_401u32.to_le_bytes());
    let other = Head::picture(Size::P1080, 1).to_bytes();
    let nonsense = *b"0123456789abcdef";
    for odd in [long, other, nonsense] {
        pretend.send(&odd).unwrap();
        assert!(pretend.closed(LONG));
        let closed = Instant::now();
        pretend.again();
        assert!(closed.elapsed() > Duration::from_millis(100), "{:?}", closed.elapsed());
    }
}

#[test]
fn a_pipe_of_someone_else_is_not_used() {
    ready();
    let name = new_name();
    let pretend = Pretend::new(&name);
    let source = source(&name, "S-1-5-18", SMALL).unwrap();
    start(&source, 0).unwrap();
    assert!(pretend.connected(LONG));
    // Closed, and not one byte of a hello before that.
    assert!(pretend.closed(LONG));
    unsafe { source.Shutdown().unwrap() };
}

#[test]
fn it_ends_quickly() {
    let name = new_name();
    let pretend = Pretend::new(&name);
    let open = open(&name, 0);
    assert!(pretend.connected(LONG));
    pretend.ask();
    for _ in 0..3 {
        open.request();
    }
    // Someone who waits for an event must not hold it up either.
    let waiting = {
        let source = AssertSend(open.source.clone());
        thread::spawn(move || {
            let AssertSend(source) = { source };
            loop {
                if let Err(e) = unsafe { source.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)) } {
                    break e.code();
                }
            }
        })
    };
    let begin = Instant::now();
    unsafe { open.source.Stop().unwrap() };
    let stopped = begin.elapsed();
    assert!(pretend.closed(LONG));
    let mut left = Vec::new();
    while let Some(event) = event(&open.stream, Duration::from_millis(100)) {
        left.push(MF_EVENT_TYPE(unsafe { event.GetType().unwrap() } as i32));
    }
    assert_eq!(left, [MEStreamStopped]);
    let begin = Instant::now();
    unsafe { open.source.Shutdown().unwrap() };
    let shut = begin.elapsed();
    assert!(stopped < Duration::from_millis(100) && shut < Duration::from_millis(100), "{stopped:?} {shut:?}");
    assert_eq!(waiting.join().unwrap(), MF_E_SHUTDOWN);
}

/// SAFETY: only Media Foundation's and our own objects, which any thread may use.
struct AssertSend<T>(T);
unsafe impl<T> Send for AssertSend<T> {}

#[test]
fn the_stream_can_be_stopped_and_run_by_itself() {
    let name = new_name();
    let pretend = Pretend::new(&name);
    let open = open(&name, 0);
    assert!(pretend.connected(LONG));
    pretend.ask();
    pretend.send_picture(P720, 1);
    open.until(&test_picture(P720, 1));
    unsafe {
        // Paused: requests wait.
        open.stream.SetStreamState(MF_STREAM_STATE_PAUSED).unwrap();
        assert_eq!(open.stream.GetStreamState().unwrap(), MF_STREAM_STATE_PAUSED);
        open.request();
        assert!(event(&open.stream, Duration::from_millis(150)).is_none());
        open.stream.SetStreamState(MF_STREAM_STATE_RUNNING).unwrap();
        open.sample();
        // Stopped: Tether hears of it at once. Running: it is called again.
        open.stream.SetStreamState(MF_STREAM_STATE_STOPPED).unwrap();
        assert!(pretend.closed(LONG));
        open.stream.SetStreamState(MF_STREAM_STATE_RUNNING).unwrap();
        assert_eq!(open.stream.GetStreamState().unwrap(), MF_STREAM_STATE_RUNNING);
    }
    pretend.again();
    assert_eq!(events(&open.stream, 2), [MEStreamStopped, MEStreamStarted]);
    pretend.send_picture(P720, 5);
    open.until(&test_picture(P720, 5));
}

#[test]
fn a_stream_nobody_chose_opens_nothing() {
    ready();
    let name = new_name();
    let pretend = Pretend::new(&name);
    let source = source(&name, &owner(), SMALL).unwrap();
    unsafe {
        let descriptor = source.CreatePresentationDescriptor().unwrap();
        descriptor.DeselectStream(0).unwrap();
        source.Start(&descriptor, &GUID::zeroed(), &PROPVARIANT::default()).unwrap();
        assert_eq!(events(&source, 1), [MESourceStarted]);
        assert!(event(&source, Duration::from_millis(50)).is_none());
        assert!(!pretend.connected(Duration::from_millis(300)));
        source.Shutdown().unwrap();
    }
}
