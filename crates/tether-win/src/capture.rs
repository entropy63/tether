//! Turns the raw bytes taken off the clipboard into a `Capture`. Runs after the
//! clipboard has been closed again, so slow work here holds nobody up.

use crate::formats::{self, Reject, Rgba};
use std::time::{Duration, Instant};
use tether_clip::{Capture, Content};

pub struct Raw {
    pub private: bool,
    pub data: RawData,
}

pub enum RawData {
    /// A `CF_HDROP` block.
    Files(Vec<u8>),
    Text {
        /// A `CF_UNICODETEXT` block.
        text: Vec<u8>,
        html: Option<Vec<u8>>,
        rtf: Option<Vec<u8>>,
    },
    /// The "PNG" format if there is a whole one, else a packed DIB.
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

/// `None` when there is nothing worth keeping.
pub fn convert(raw: Raw) -> Option<Capture> {
    let content = match raw.data {
        RawData::Files(block) => files(&block),
        RawData::Text { text, html, rtf } => text_content(&text, html, rtf),
        RawData::Png(data) => png(data),
        RawData::Dib(data) => formats::dib_to_rgba(&data).and_then(|img| {
            let png = formats::encode_png(&img)?;
            picture(png, img)
        }),
    };
    match content {
        Ok(content) => Some(Capture { content, private: raw.private }),
        Err(Reject::TooLarge) => {
            log::info!("copy ignored: too large");
            None
        }
        Err(Reject::Bad) => {
            log::info!("copy ignored: not readable");
            None
        }
    }
}

fn text_content(block: &[u8], html: Option<Vec<u8>>, rtf: Option<Vec<u8>>) -> Result<Content, Reject> {
    let text = formats::unicode_text(block)?.ok_or(Reject::Bad)?;
    let rich = |d: Option<Vec<u8>>| d.map(formats::trim_nuls).filter(|d| !d.is_empty());
    Ok(Content::Text { text, html: rich(html), rtf: rich(rtf) })
}

fn files(block: &[u8]) -> Result<Content, Reject> {
    let paths = formats::parse_dropfiles(block);
    if paths.is_empty() {
        return Err(Reject::Bad);
    }
    // Sizes are only for show: stop asking if the disk is slow (folders count as 0).
    let started = Instant::now();
    let mut bytes = 0u64;
    for path in &paths {
        if started.elapsed() > Duration::from_millis(500) {
            break;
        }
        if let Ok(meta) = std::fs::metadata(path) {
            if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    Ok(Content::Files { paths, bytes })
}

/// Keeps the program's own PNG bytes; only the thumbnail is made here.
fn png(data: Vec<u8>) -> Result<Content, Reject> {
    if data.len() > formats::MAX_PNG {
        return Err(Reject::TooLarge);
    }
    let img = formats::decode_png(&data)?;
    picture(data, img)
}

fn picture(png: Vec<u8>, img: Rgba) -> Result<Content, Reject> {
    let thumb = formats::encode_png(&formats::thumbnail(&img))?;
    Ok(Content::Image { png, width: img.width, height: img.height, thumb })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{build_dropfiles, encode_png, rgba_to_dibv5, utf16z};

    fn run(data: RawData) -> Option<Content> {
        convert(Raw { private: false, data }).map(|c| c.content)
    }

    #[test]
    fn text_keeps_its_rich_forms_and_private_flag() {
        let raw = Raw {
            private: true,
            data: RawData::Text { text: utf16z("hi"), html: Some(b"<b>hi</b>\0\0".to_vec()), rtf: Some(vec![0]) },
        };
        let c = convert(raw).unwrap();
        assert!(c.private);
        assert!(c.content == Content::Text { text: "hi".into(), html: Some(b"<b>hi</b>".to_vec()), rtf: None });
    }

    #[test]
    fn files_are_listed_with_their_size() {
        let dir = std::env::temp_dir().join(format!("tether-win-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.bin");
        std::fs::write(&file, [1; 33]).unwrap();
        let paths = vec![file.display().to_string(), dir.display().to_string(), "nowhere".into()];
        let got = run(RawData::Files(build_dropfiles(&paths)));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(got == Some(Content::Files { paths, bytes: 33 }));
        assert!(run(RawData::Files(build_dropfiles(&[]))).is_none());
    }

    #[test]
    fn pictures_become_png_with_a_thumbnail() {
        let img = Rgba { width: 200, height: 100, data: [1, 2, 3, 255].repeat(200 * 100) };
        for data in [RawData::Dib(rgba_to_dibv5(&img)), RawData::Png(encode_png(&img).unwrap())] {
            let Some(Content::Image { png, width, height, thumb }) = run(data) else { panic!("no picture") };
            assert_eq!((width, height), (200, 100));
            assert_eq!(formats::decode_png(&png).unwrap(), img);
            let small = formats::decode_png(&thumb).unwrap();
            assert_eq!((small.width, small.height), (88, 44));
        }
        assert!(run(RawData::Png(b"junk".to_vec())).is_none());
        assert!(run(RawData::Dib(vec![40, 0, 0, 0])).is_none());
    }
}
