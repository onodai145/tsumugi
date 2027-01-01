//! WAV の 16bit PCM の標本に音量を掛ける(OS ごとの音量指定の範囲の違いを吸収する)。

const PCM: u16 = 1;
const EXTENSIBLE: u16 = 0xFFFE;

/// 16bit PCM の data チャンクの位置と長さ。16bit PCM でない・読めないときは `None`。data チャンクのサイズが
/// 実際より大きい(0xFFFFFFFF など)ときは、残りのバイト数。
fn pcm16_data(wav: &[u8]) -> Option<(usize, usize)> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |at: usize| Some(u16::from_le_bytes(wav.get(at..at + 2)?.try_into().ok()?));
    let mut pcm16 = false;
    let mut pos = 12usize;
    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let size = u32::from_le_bytes(wav[pos + 4..pos + 8].try_into().ok()?) as usize;
        let body = pos + 8;
        if id == b"fmt " {
            let format = u16_at(body)?;
            // EXTENSIBLE の本当のフォーマットは、サブフォーマットの GUID の先頭 2 バイト。
            let format = if format == EXTENSIBLE && size >= 40 {
                u16_at(body + 24)?
            } else {
                format
            };
            pcm16 = size >= 16 && format == PCM && u16_at(body + 14)? == 16;
        } else if id == b"data" {
            return pcm16.then(|| (body, size.min(wav.len() - body)));
        }
        pos = body.checked_add(size)?.checked_add(size & 1)?;
    }
    None
}

/// 16bit PCM の WAV の標本に `volume` を掛ける(範囲を超えたら飽和)。それ以外は、そのまま返す。
pub fn scale_volume(mut wav: Vec<u8>, volume: f32) -> Vec<u8> {
    if volume == 1.0 {
        return wav;
    }
    let Some((start, len)) = pcm16_data(&wav) else {
        return wav;
    };
    for sample in wav[start..start + len].chunks_exact_mut(2) {
        let scaled = f32::from(i16::from_le_bytes([sample[0], sample[1]])) * volume;
        let scaled = scaled.round().clamp(-32768.0, 32767.0) as i16;
        sample.copy_from_slice(&scaled.to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `format` は WAVE のフォーマット番号。`data_size` は data チャンクに書くサイズ(省略時は実際の長さ)。
    fn wav(format: u16, bits: u16, data: &[u8], data_size: Option<u32>) -> Vec<u8> {
        let mut fmt = vec![];
        fmt.extend_from_slice(&format.to_le_bytes());
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&8000u32.to_le_bytes());
        fmt.extend_from_slice(&16_000u32.to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        build(&fmt, data, data_size)
    }

    /// `WAVE_FORMAT_EXTENSIBLE`。`sub` はサブフォーマット(1 = PCM、3 = float)。
    fn extensible(sub: u16, data: &[u8]) -> Vec<u8> {
        let mut fmt = vec![];
        fmt.extend_from_slice(&0xFFFEu16.to_le_bytes());
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&8000u32.to_le_bytes());
        fmt.extend_from_slice(&16_000u32.to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        fmt.extend_from_slice(&22u16.to_le_bytes()); // cbSize
        fmt.extend_from_slice(&16u16.to_le_bytes()); // valid bits
        fmt.extend_from_slice(&4u32.to_le_bytes()); // channel mask
        fmt.extend_from_slice(&sub.to_le_bytes());
        fmt.extend_from_slice(&[0; 14]);
        build(&fmt, data, None)
    }

    fn build(fmt: &[u8], data: &[u8], data_size: Option<u32>) -> Vec<u8> {
        let mut v = b"RIFF".to_vec();
        v.extend_from_slice(&((20 + fmt.len() + data.len()) as u32).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        v.extend_from_slice(fmt);
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data_size.unwrap_or(data.len() as u32).to_le_bytes());
        v.extend_from_slice(data);
        v
    }

    fn pcm(samples: &[i16]) -> Vec<u8> {
        samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    const S: [i16; 4] = [100, -100, 20000, -20000];

    #[test]
    fn volume_scales_and_saturates_16bit_pcm() {
        let src = wav(1, 16, &pcm(&S), None);
        assert_eq!(
            scale_volume(src.clone(), 2.0),
            wav(1, 16, &pcm(&[200, -200, 32767, -32768]), None)
        );
        assert_eq!(
            scale_volume(src, 0.5),
            wav(1, 16, &pcm(&[50, -50, 10000, -10000]), None)
        );
        assert_eq!(
            scale_volume(extensible(1, &pcm(&S)), 0.5),
            extensible(1, &pcm(&[50, -50, 10000, -10000]))
        );
    }

    #[test]
    fn volume_one_or_a_non_pcm16_wav_is_returned_unchanged() {
        let src = wav(1, 16, &pcm(&S), None);
        assert_eq!(scale_volume(src.clone(), 1.0), src);
        for other in [
            wav(1, 8, &pcm(&S), None),
            wav(3, 32, &pcm(&S), None),
            extensible(3, &pcm(&S)),
            b"junk".to_vec(),
            Vec::new(),
            src[..30].to_vec(),
        ] {
            assert_eq!(scale_volume(other.clone(), 0.5), other);
        }
    }

    #[test]
    fn volume_handles_an_unknown_data_size_and_an_odd_tail() {
        let mut data = pcm(&S);
        data.push(0x7f);
        let mut expected = pcm(&[50, -50, 10000, -10000]);
        expected.push(0x7f);
        assert_eq!(
            scale_volume(wav(1, 16, &data, Some(u32::MAX)), 0.5),
            wav(1, 16, &expected, Some(u32::MAX))
        );
        assert_eq!(
            scale_volume(wav(1, 16, &data, None), 0.5),
            wav(1, 16, &expected, None)
        );
    }
}
