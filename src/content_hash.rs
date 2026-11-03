/// SHA-256 over the exact concatenation of the supplied byte slices.
pub(crate) fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut context = ring::digest::Context::new(&ring::digest::SHA256);
    for part in parts {
        context.update(part);
    }
    crate::codec::hex_encode(context.finish().as_ref())
}
