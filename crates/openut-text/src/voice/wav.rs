//! Check the exact PCM format and the limits specified in setup-voice.md §5.4.

const SAMPLE_RATE: usize = 24_000;
const MAX_SILENCE: usize = SAMPLE_RATE / 10;
// Peak magnitude divided by 32768 is at most 10^(-5/20). A magnitude
// divided by 32768 is less than 10^(-50/20) if it is at most 103.
const MAX_PEAK: u16 = 18_426;
const SILENT_PEAK: u16 = 103;
const FORMAT: [u8; 16] = [1, 0, 1, 0, 0xc0, 0x5d, 0, 0, 0x80, 0xbb, 0, 0, 2, 0, 16, 0];

fn pcm(wav: &[u8]) -> Option<&[[u8; 2]]> {
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let length = u32::from_le_bytes(wav.get(4..8)?.try_into().ok()?) as usize;
    if length != wav.len().checked_sub(8)? {
        return None;
    }
    let mut chunks = wav.get(12..)?;
    let mut format_seen = false;
    let mut data = None;
    while !chunks.is_empty() {
        let length = u32::from_le_bytes(chunks.get(4..8)?.try_into().ok()?) as usize;
        let rest = chunks.get(8..)?;
        let body = rest.get(..length)?;
        match chunks.get(..4)? {
            b"fmt " if !format_seen && data.is_none() => {
                let format = body.get(..16)?;
                if format != FORMAT || !matches!(body.get(16..)?, [] | [0, 0]) {
                    return None;
                }
                format_seen = true;
            }
            b"data" if format_seen && data.is_none() => {
                let (frames, trailing) = body.as_chunks::<2>();
                if frames.is_empty() || !trailing.is_empty() {
                    return None;
                }
                data = Some(frames);
            }
            b"fmt " | b"data" => return None,
            _ => {}
        }
        // RIFF pads chunks of odd length with one byte.
        chunks = rest.get(length..)?.get(length % 2..)?;
    }
    data
}

pub(super) fn duration_ms(wav: &[u8], max_s: f64) -> Result<u32, String> {
    let samples = pcm(wav).ok_or_else(|| {
        "WAV は 24 kHz・16 ビット・モノラルのリニア PCM にしてください".to_owned()
    })?;
    if samples.len() as f64 / SAMPLE_RATE as f64 > max_s {
        return Err(format!("WAV が長さの上限（{max_s} 秒）を超えています"));
    }
    let magnitude = |sample| i16::from_le_bytes(sample).unsigned_abs();
    let silent = |sample: &[u8; 2]| magnitude(*sample) <= SILENT_PEAK;
    if samples.iter().take(MAX_SILENCE + 1).all(silent) && samples.len() > MAX_SILENCE {
        return Err("WAV の先頭の無音が 0.1 秒を超えています".to_owned());
    }
    if samples.iter().rev().take(MAX_SILENCE + 1).all(silent) && samples.len() > MAX_SILENCE {
        return Err("WAV の末尾の無音が 0.1 秒を超えています".to_owned());
    }
    if samples.iter().any(|sample| magnitude(*sample) > MAX_PEAK) {
        return Err("WAV のピークが −5 dBFS を超えています".to_owned());
    }
    // Round up so the reported time never ends before the last sample.
    u32::try_from(samples.len().div_ceil(SAMPLE_RATE / 1000))
        .map_err(|_| "WAV の長さをミリ秒に変換できません".to_owned())
}
