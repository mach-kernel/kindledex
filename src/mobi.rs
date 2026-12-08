use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
fn u16_at(data: &[u8], i: usize) -> Result<usize> {
    Ok(u16::from_be_bytes(data.get(i..i + 2).context("short MOBI field")?.try_into()?) as usize)
}

fn u32_at(data: &[u8], i: usize) -> Result<usize> {
    Ok(u32::from_be_bytes(data.get(i..i + 4).context("short MOBI field")?.try_into()?) as usize)
}

fn decompress(block: &[u8], out: &mut Vec<u8>) -> Result<()> {
    let base = out.len();
    let mut i = 0;
    while i < block.len() {
        let c = block[i];
        i += 1;
        match c {
            1..=8 => {
                let end = i + usize::from(c);
                out.extend_from_slice(block.get(i..end).context("short PalmDOC literal")?);
                i = end;
            }
            0 | 9..=127 => out.push(c),
            192..=255 => out.extend([b' ', c ^ 128]),
            _ => {
                let pair = (usize::from(c) << 8)
                    | usize::from(*block.get(i).context("short PalmDOC reference")?);
                i += 1;
                let distance = (pair >> 3) & 2047;
                ensure!(
                    distance > 0 && distance <= out.len() - base,
                    "invalid PalmDOC reference"
                );
                for _ in 0..(pair & 7) + 3 {
                    out.push(out[out.len() - distance]);
                }
            }
        }
    }
    Ok(())
}

pub fn text(path: &Path, edition: Option<&str>) -> Result<Vec<u8>> {
    let data = fs::read(path)?;
    ensure!(
        data.get(60..68) == Some(b"BOOKMOBI"),
        "expected PalmDB MOBI"
    );
    let count = u16_at(&data, 76)?;
    let mut offsets = (0..count)
        .map(|i| u32_at(&data, 78 + 8 * i))
        .collect::<Result<Vec<_>>>()?;
    offsets.push(data.len());
    ensure!(count > 0 && offsets.is_sorted(), "invalid PalmDB offsets");
    let header = &data[offsets[0]..offsets[1]];
    let length = u32_at(header, 4)?;
    let records = u16_at(header, 8)?;
    ensure!(
        records < count && u16_at(header, 0)? == 2,
        "expected PalmDOC compression"
    );
    if let Some(ed) = edition {
        let langs = [
            u32_at(header, 92)? & 255,
            u32_at(header, 96)? & 255,
            u32_at(header, 100)? & 255,
        ];
        ensure!(
            langs == [24, 24, if ed == "ro" { 24 } else { 9 }],
            "wrong dictionary languages {langs:?}"
        );
        let orth = u32_at(header, 40)?;
        ensure!(
            orth < count && data.get(offsets[orth]..offsets[orth] + 4) == Some(b"INDX"),
            "missing orthographic index"
        );
    }
    let flags = u32_at(header, 240)?;
    let mut text = Vec::new();
    for i in 1..=records {
        let mut block = &data[offsets[i]..offsets[i + 1]];
        for _ in 0..(flags >> 1).count_ones() {
            let mut size = 0;
            for &b in &block[block.len().saturating_sub(4)..] {
                if b & 128 != 0 {
                    size = 0;
                }
                size = (size << 7) | usize::from(b & 127);
            }
            ensure!(
                size > 0 && size <= block.len(),
                "invalid trailing record size"
            );
            block = &block[..block.len() - size];
        }
        if flags & 1 != 0 {
            let size = usize::from(block.last().context("empty MOBI record")? & 3) + 1;
            block = block
                .get(
                    ..block
                        .len()
                        .checked_sub(size)
                        .context("short trailing record")?,
                )
                .context("invalid trailing record")?;
        }
        decompress(block, &mut text)?;
        ensure!(text.len() <= length, "decoded text exceeds header length");
    }
    ensure!(text.len() == length, "MOBI text length mismatch");
    Ok(text)
}

pub fn fix_dates(path: &Path) -> Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    file.seek(SeekFrom::Start(60))?;
    let mut magic = [0; 8];
    file.read_exact(&mut magic)?;
    ensure!(&magic == b"BOOKMOBI", "expected compiled MOBI");
    file.seek(SeekFrom::Start(36))?;
    for _ in 0..2 {
        file.write_all(&3_879_273_600u32.to_be_bytes())?;
    }
    Ok(())
}

pub fn heading(article: &[u8]) -> Result<String> {
    let text = article
        .strip_prefix(b"<b>")
        .context("entry lacks heading")?;
    let end = text
        .windows(4)
        .position(|w| w == b"</b>")
        .context("unterminated heading")?;
    Ok(
        html_escape::decode_html_entities(std::str::from_utf8(&text[..end])?)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palmdoc_records() {
        let mut out = Vec::new();
        decompress(&[3, b'a', b'b', b'c', 128, 24, 225], &mut out).unwrap();
        assert_eq!(out, b"abcabc a");
        assert!(decompress(&[128, 8], &mut out).is_err());
    }
}
