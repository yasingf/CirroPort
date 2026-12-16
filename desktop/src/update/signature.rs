use ring::digest::{Context, SHA256};
use std::io::{self, Read};

/// Bind each signature to one product, complete versioned filename, length and content.
pub fn message(name: &str, mut input: impl Read) -> io::Result<Vec<u8>> {
    let mut ctx = Context::new(&SHA256);
    let mut bytes = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        ctx.update(&buf[..n]);
    }
    let mut result = format!("CirroPort update v1\n{name}\n{bytes}\n").into_bytes();
    result.extend_from_slice(ctx.finish().as_ref());
    Ok(result)
}
