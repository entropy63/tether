//! Windows' own text reader (`Windows.Media.Ocr`): it works on this PC, and nothing is
//! sent anywhere. It reads the languages whose "optical character recognition" Windows
//! has installed.

use windows::core::HSTRING;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

use crate::pictures::{self, Bitmap, Reading, MAX_SIDE};

/// Readers tried on each picture, the person's first language before the others.
const MAX_READERS: usize = 3;

fn readers() -> Vec<OcrEngine> {
    let mut readers = Vec::new();
    let mut tags: Vec<HSTRING> = Vec::new();
    let mut add = |engine: windows::core::Result<OcrEngine>| {
        let Ok(engine) = engine else { return };
        let Ok(tag) = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()) else { return };
        if readers.len() < MAX_READERS && !tags.contains(&tag) {
            tags.push(tag);
            readers.push(engine);
        }
    };
    add(OcrEngine::TryCreateFromUserProfileLanguages());
    if let Ok(languages) = OcrEngine::AvailableRecognizerLanguages() {
        for language in languages {
            add(OcrEngine::TryCreateFromLanguage(&language));
        }
    }
    readers
}

fn recognise(reader: &OcrEngine, bitmap: &SoftwareBitmap) -> windows::core::Result<Vec<String>> {
    let mut lines = Vec::new();
    for line in reader.RecognizeAsync(bitmap)?.join()?.Lines()? {
        lines.push(pictures::reading_order(line.Text()?.to_string_lossy()));
    }
    Ok(lines)
}

fn software_bitmap(b: &Bitmap) -> windows::core::Result<SoftwareBitmap> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(&b.bgra)?;
    let (width, height) = (b.width as i32, b.height as i32);
    SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, width, height)
}

fn read(readers: &[OcrEngine], png: &[u8]) -> Reading {
    if readers.is_empty() {
        return Reading::NoReader;
    }
    let limit = OcrEngine::MaxImageDimension().map_or(MAX_SIDE, |max| max.min(MAX_SIDE));
    let Some(bitmap) = pictures::prepare(png, limit).and_then(|b| software_bitmap(&b).ok()) else {
        return Reading::Unreadable;
    };
    let mut lines: Vec<String> = Vec::new();
    let mut answered = false;
    for reader in readers {
        if let Ok(found) = recognise(reader, &bitmap) {
            answered = true;
            for line in found {
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
    }
    if answered {
        // One line, so that words that wrapped are still found together.
        Reading::Text(lines.join(" "))
    } else {
        Reading::Unreadable
    }
}

/// Be the reader (`pictures`) until the app closes the pipe.
pub fn serve_pictures() {
    // Fine if the thread is already set up.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let readers = readers();
    let _ = pictures::serve(std::io::stdin().lock(), std::io::stdout().lock(), |png| read(&readers, &png));
}
