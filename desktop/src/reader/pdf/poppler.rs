//! Use the distribution's optional poppler-utils through pipes, without
//! passing provider URLs, filenames or credentials to another process.
use super::*;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const MISSING: &str = "预览 PDF 需要系统安装 poppler-utils";
fn run(program: &str, args: &[&str], data: &[u8], limit: u64) -> ReadResult<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MISSING)?;
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap().take(limit + 1);
    thread::scope(|s| {
        let writer = s.spawn(move || input.write_all(data));
        let reader = s.spawn(move || {
            let mut result = vec![];
            output.read_to_end(&mut result).map(|_| result)
        });
        let start = Instant::now();
        let ok = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if start.elapsed() < Duration::from_secs(18) => {
                    thread::sleep(Duration::from_millis(20))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        let _ = writer.join();
        let bytes = reader.join().map_err(|_| RENDER)?.map_err(|_| RENDER)?;
        if !ok || bytes.len() as u64 > limit {
            return Err(INVALID);
        }
        Ok(bytes)
    })
}
pub(super) struct File {
    data: Vec<u8>,
    count: u32,
}
impl File {
    pub fn open(data: Vec<u8>) -> ReadResult<Self> {
        let info = run("pdfinfo", &["-"], &data, 1024 * 1024)?;
        let count = String::from_utf8_lossy(&info)
            .lines()
            .find_map(|l| l.strip_prefix("Pages:")?.trim().parse::<u32>().ok())
            .filter(|n| *n > 0 && *n <= i32::MAX as u32)
            .ok_or(INVALID)?;
        Ok(Self { data, count })
    }
    pub fn page(&self, index: u32) -> ReadResult<Page> {
        if index >= self.count {
            return Err(RENDER);
        }
        let number = (index + 1).to_string();
        let png = run(
            "pdftoppm",
            &[
                "-q",
                "-singlefile",
                "-f",
                &number,
                "-l",
                &number,
                "-scale-to",
                &EDGE.to_string(),
                "-png",
                "-",
            ],
            &self.data,
            24 * 1024 * 1024,
        )?;
        let pixels = super::page_pixels(&png)?;
        Ok(Page {
            pixels,
            index,
            count: self.count,
        })
    }
}
