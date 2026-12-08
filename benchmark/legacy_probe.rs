// Compiled as a child of Kindling's lookup module in an isolated source copy.
use super::{Device, answer, open};
use std::{env, fs, io::{self, BufRead, Write}};

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let model = match args.next().as_deref() {
        Some("kindle4") => Device::Kindle4,
        Some("paperwhite5") => Device::Paperwhite5,
        _ => return Err("Expected kindle4 or paperwhite5".into()),
    };
    let data = fs::read(args.next().ok_or("Missing MOBI path")?)?;
    let (mut report, index) = open(&data);
    let index = index.ok_or("Missing orthographic index")?;
    if report.kindle_skips_index() || report.order_breaks != 0 {
        return Err("MOBI index pointer or label order is invalid".into());
    }
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for line in io::stdin().lock().lines() {
        report.result = None;
        report.would_open = None;
        report.stop_word = false;
        answer(&mut report, &index, &line?, model, None);
        match &report.result {
            Some(hit) => writeln!(out, "{}", hit.position)?,
            None => writeln!(out, "-")?,
        }
    }
    out.flush()?;
    Ok(())
}
