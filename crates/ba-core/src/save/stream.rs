use std::io::{self, BufRead, Read};

use flate2::bufread::GzDecoder;

use super::DecodeError;

const STREAM_BUF_SIZE: usize = 256 * 1024;

struct PrefixBuf<R: BufRead> {
    prefix: Option<u8>,
    inner: R,
}

impl<R: BufRead> Read for PrefixBuf<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(b) = self.prefix.take() {
            buf[0] = b;
            return Ok(1);
        }
        self.inner.read(buf)
    }
}

impl<R: BufRead> BufRead for PrefixBuf<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if let Some(ref b) = self.prefix {
            return Ok(std::slice::from_ref(b));
        }
        self.inner.fill_buf()
    }

    fn consume(&mut self, amt: usize) {
        if amt == 0 {
            return;
        }
        if self.prefix.is_some() {
            self.prefix = None;
            if amt > 1 {
                self.inner.consume(amt - 1);
            }
        } else {
            self.inner.consume(amt);
        }
    }
}

pub struct GzipStream<R: BufRead> {
    decoder: Option<GzDecoder<PrefixBuf<R>>>,
    buf: Vec<u8>,
    pos: usize,
    end: usize,
    total_read: usize,
    limit: usize,
    eof: bool,
}

impl<R: BufRead> GzipStream<R> {
    pub fn new(mut reader: R, limit: usize) -> Result<Self, DecodeError> {
        if limit == 0 {
            return Err(DecodeError::InvalidLimit(
                "max_decompressed_bytes must be a positive integer",
            ));
        }
        let head = reader
            .fill_buf()
            .map_err(|_| DecodeError::Gzip("Failed to read gzip header"))?;
        if head.is_empty() || head[0] != 0x1F {
            return Err(DecodeError::Gzip("Not a gzipped file"));
        }
        let wrapped = if head.len() >= 2 {
            if head[1] != 0x8B {
                return Err(DecodeError::Gzip("Not a gzipped file"));
            }
            PrefixBuf {
                prefix: None,
                inner: reader,
            }
        } else {
            reader.consume(1);
            let next = reader
                .fill_buf()
                .map_err(|_| DecodeError::Gzip("Failed to read gzip header"))?;
            if next.is_empty() || next[0] != 0x8B {
                return Err(DecodeError::Gzip("Not a gzipped file"));
            }
            PrefixBuf {
                prefix: Some(0x1F),
                inner: reader,
            }
        };
        let buf_cap = limit.saturating_add(1).min(STREAM_BUF_SIZE);
        let mut stream = Self {
            decoder: Some(GzDecoder::new(wrapped)),
            buf: vec![0u8; buf_cap],
            pos: 0,
            end: 0,
            total_read: 0,
            limit,
            eof: false,
        };
        stream.refill(1)?;
        Ok(stream)
    }

    #[inline(always)]
    pub fn buffered(&self) -> &[u8] {
        &self.buf[self.pos..self.end]
    }

    #[inline(always)]
    pub fn advance(&mut self, n: usize) {
        self.pos += n;
    }

    #[inline(always)]
    pub fn buffered_len(&self) -> usize {
        self.end - self.pos
    }

    #[inline(always)]
    pub fn consumed(&self) -> usize {
        self.total_read - (self.end - self.pos)
    }

    #[inline(always)]
    pub fn remaining_limit(&self) -> usize {
        self.limit.saturating_sub(self.consumed())
    }

    fn advance_member(&mut self) -> Result<bool, DecodeError> {
        let Some(dec) = self.decoder.take() else {
            self.eof = true;
            return Ok(false);
        };
        let mut reader = dec.into_inner();
        loop {
            let avail = reader
                .fill_buf()
                .map_err(|_| DecodeError::Gzip("Invalid or truncated gzip save"))?;
            if avail.is_empty() {
                self.eof = true;
                return Ok(false);
            }
            if avail[0] == 0 {
                let zeros = avail.iter().take_while(|&&b| b == 0).count();
                reader.consume(zeros);
                continue;
            }
            if avail[0] != 0x1F {
                return Err(DecodeError::Gzip("Invalid or truncated gzip save"));
            }
            if avail.len() == 1 {
                reader.consume(1);
                let next = reader
                    .fill_buf()
                    .map_err(|_| DecodeError::Gzip("Invalid or truncated gzip save"))?;
                if next.is_empty() || next[0] != 0x8B {
                    return Err(DecodeError::Gzip("Invalid or truncated gzip save"));
                }
                reader.prefix = Some(0x1F);
                self.decoder = Some(GzDecoder::new(reader));
                return Ok(true);
            }
            if avail[1] != 0x8B {
                return Err(DecodeError::Gzip("Invalid or truncated gzip save"));
            }
            self.decoder = Some(GzDecoder::new(reader));
            return Ok(true);
        }
    }

    #[cold]
    #[inline(never)]
    fn refill(&mut self, min_bytes: usize) -> Result<bool, DecodeError> {
        if self.pos > 0 {
            let rem = self.end - self.pos;
            if rem > 0 {
                self.buf.copy_within(self.pos..self.end, 0);
            }
            self.pos = 0;
            self.end = rem;
        }
        while self.end < min_bytes && !self.eof {
            let allowed = self.limit.saturating_add(1).saturating_sub(self.total_read);
            if allowed == 0 {
                return Err(DecodeError::LimitExceeded);
            }
            let space = self.buf.len() - self.end;
            if space == 0 {
                break;
            }
            let to_read = space.min(allowed);
            let read_res = match self.decoder.as_mut() {
                Some(dec) => dec.read(&mut self.buf[self.end..self.end + to_read]),
                None => {
                    self.eof = true;
                    break;
                }
            };
            match read_res {
                Ok(0) => {
                    if !self.advance_member()? {
                        break;
                    }
                }
                Ok(n) => {
                    self.end += n;
                    self.total_read += n;
                    if self.total_read > self.limit {
                        return Err(DecodeError::LimitExceeded);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(DecodeError::Gzip("Invalid or truncated gzip save")),
            }
        }
        Ok(self.end - self.pos >= min_bytes)
    }

    #[inline(always)]
    pub fn read_u8(&mut self) -> Result<u8, DecodeError> {
        if self.pos < self.end {
            let b = self.buf[self.pos];
            self.pos += 1;
            return Ok(b);
        }
        self.read_u8_slow()
    }

    #[cold]
    #[inline(never)]
    fn read_u8_slow(&mut self) -> Result<u8, DecodeError> {
        if !self.refill(1)? {
            return Err(DecodeError::Format("truncated Easy Save 3 stream"));
        }
        let b = self.buf[self.pos];
        self.pos += 1;
        Ok(b)
    }

    #[inline(always)]
    pub fn read_fixed<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        if let Some(avail) = self.buf.get(self.pos..self.end)
            && let Some((head, _)) = avail.split_first_chunk::<N>()
        {
            let arr = *head;
            self.pos += N;
            return Ok(arr);
        }
        self.read_fixed_slow()
    }

    #[cold]
    #[inline(never)]
    fn read_fixed_slow<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        if !self.refill(N)? {
            return Err(DecodeError::Format("truncated Easy Save 3 stream"));
        }
        let arr: [u8; N] = self.buf[self.pos..self.pos + N]
            .try_into()
            .map_err(|_| DecodeError::Format("truncated Easy Save 3 stream"))?;
        self.pos += N;
        Ok(arr)
    }

    #[inline(always)]
    pub fn read_i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_le_bytes(self.read_fixed::<4>()?))
    }

    #[inline(always)]
    pub fn read_u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.read_fixed::<4>()?))
    }

    #[inline(always)]
    pub fn read_i64(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_le_bytes(self.read_fixed::<8>()?))
    }

    #[inline(always)]
    pub fn read_u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.read_fixed::<2>()?))
    }

    #[inline(always)]
    pub fn read_i16(&mut self) -> Result<i16, DecodeError> {
        Ok(i16::from_le_bytes(self.read_fixed::<2>()?))
    }

    #[inline(always)]
    pub fn read_f64(&mut self) -> Result<f64, DecodeError> {
        Ok(f64::from_le_bytes(self.read_fixed::<8>()?))
    }

    #[inline(always)]
    pub fn read_short_slice(&mut self, n: usize) -> Result<&[u8], DecodeError> {
        if self.end - self.pos >= n {
            let start = self.pos;
            self.pos += n;
            return Ok(&self.buf[start..start + n]);
        }
        self.read_short_slice_slow(n)
    }

    #[cold]
    #[inline(never)]
    fn read_short_slice_slow(&mut self, n: usize) -> Result<&[u8], DecodeError> {
        if !self.refill(n)? {
            return Err(DecodeError::Format("truncated Easy Save 3 stream"));
        }
        let start = self.pos;
        self.pos += n;
        Ok(&self.buf[start..start + n])
    }

    pub fn read_exact_into_vec(&mut self, n: usize, dst: &mut Vec<u8>) -> Result<(), DecodeError> {
        if n > self.remaining_limit() {
            return Err(DecodeError::Format("length exceeds stream bounds"));
        }
        dst.clear();
        dst.reserve(n.min(64 * 1024));
        let mut rem = n;
        while rem > 0 {
            let avail = self.end - self.pos;
            if avail == 0 {
                if !self.refill(1)? {
                    return Err(DecodeError::Format("truncated Easy Save 3 stream"));
                }
                continue;
            }
            let take = avail.min(rem);
            dst.extend_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
            rem -= take;
        }
        Ok(())
    }

    pub fn skip_exact(&mut self, n: usize) -> Result<(), DecodeError> {
        if n > self.remaining_limit() {
            return Err(DecodeError::Format("skip length exceeds stream bounds"));
        }
        let mut rem = n;
        while rem > 0 {
            let avail = self.end - self.pos;
            if avail == 0 {
                if !self.refill(1)? {
                    return Err(DecodeError::Format("truncated Easy Save 3 stream"));
                }
                continue;
            }
            let take = avail.min(rem);
            self.pos += take;
            rem -= take;
        }
        Ok(())
    }

    pub fn verify_eof(&mut self) -> Result<usize, DecodeError> {
        if self.pos < self.end {
            return Err(DecodeError::Format("trailing unread bytes after root"));
        }
        while !self.eof {
            let mut probe = [0u8; 64];
            let read_res = match self.decoder.as_mut() {
                Some(dec) => dec.read(&mut probe),
                None => {
                    self.eof = true;
                    break;
                }
            };
            match read_res {
                Ok(0) => {
                    if !self.advance_member()? {
                        break;
                    }
                }
                Ok(n) => {
                    self.total_read = self.total_read.saturating_add(n);
                    if self.total_read > self.limit {
                        return Err(DecodeError::LimitExceeded);
                    }
                    return Err(DecodeError::Format("trailing unread bytes after root"));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(DecodeError::Gzip("Invalid or truncated gzip save")),
            }
        }
        Ok(self.total_read)
    }

    #[inline(always)]
    pub fn max_short_slice(&self) -> usize {
        self.buf.len()
    }
}

pub fn decompress_gzip(raw: &[u8], limit: usize) -> Result<Vec<u8>, DecodeError> {
    let mut stream = GzipStream::new(raw, limit)?;
    let mut out = Vec::new();
    loop {
        let avail = stream.buffered();
        if !avail.is_empty() {
            out.extend_from_slice(avail);
            let n = avail.len();
            stream.advance(n);
        }
        if !stream.refill(1)? {
            break;
        }
    }
    Ok(out)
}
