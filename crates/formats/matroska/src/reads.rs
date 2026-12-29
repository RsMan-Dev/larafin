//! Reads of the Matroska file itself: exact and short reads at an offset, an element's header there, and reads run in parallel.

use std::fs::File;
#[cfg(unix)]
use std::os::unix::fs::FileExt;
#[cfg(windows)]
use std::os::windows::fs::FileExt;

use crate::ebml::header;

/// The bytes of `f` from `at` up to `len`, fewer only at the end of the file.
pub(crate) fn pread_upto(f: &File, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; len];
    let mut done = 0;
    while done < len {
        #[cfg(unix)]
        let read = f.read_at(&mut bytes[done..], at + done as u64).ok()?;
        #[cfg(windows)]
        let read = f.seek_read(&mut bytes[done..], at + done as u64).ok()?;
        if read == 0 {
            break;
        }
        done += read;
    }
    bytes.truncate(done);
    Some(bytes)
}

/// Exactly `len` bytes of `f` from `at`: a short read is no bytes at all (a file cut or still being copied).
pub(crate) fn pread(f: &File, at: u64, len: usize) -> Option<Vec<u8>> {
    let bytes = pread_upto(f, at, len)?;
    (bytes.len() == len).then_some(bytes)
}

/// The id, body size and body start of the element at `at`. The header is at most 12 bytes, and an element in the file's
/// last bytes has fewer: the read stops at the end of the file, so that element still has its header.
pub(crate) fn head(f: &File, at: u64) -> Option<(u32, u64, u64)> {
    let bytes = pread_upto(f, at, 12)?;
    let (id, size, len) = header(&bytes)?;
    Some((id, size, at.checked_add(len as u64)?))
}

/// Reads at random: the kernel does not read ahead after each seek, which would read 128 KB or more per block.
pub(crate) fn advise_random(f: &File) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::AsRawFd;
        unsafe extern "C" {
            fn posix_fadvise(fd: i32, offset: i64, len: i64, advice: i32) -> i32;
        }
        const POSIX_FADV_RANDOM: i32 = 1;
        // SAFETY: the descriptor is open for the life of the call; the advice does not touch the data.
        unsafe { posix_fadvise(f.as_raw_fd(), 0, 0, POSIX_FADV_RANDOM) };
    }
}

/// Runs `read` at each offset with 32 blocking reads in flight on a fixed pool of threads, the offsets taken in ascending
/// order so the disk can order its seeks. Each slot is None when its read panicked.
pub(crate) fn parallel<T: Send>(offsets: &[u64], read: impl Fn(u64) -> T + Sync) -> Vec<Option<T>> {
    const WORKERS: usize = 32;
    let mut order: Vec<usize> = (0..offsets.len()).collect();
    order.sort_by_key(|&i| offsets[i]);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Option<T>> = (0..offsets.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS.min(offsets.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    while let Some(&i) = order.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        done.push((i, read(offsets[i])));
                    }
                    done
                })
            })
            .collect();
        for worker in workers {
            for (i, value) in worker.join().unwrap_or_default() {
                out[i] = Some(value);
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{TempFile, element};
    use crate::ebml::TIMESTAMP;

    #[test]
    fn pread_gives_exactly_the_bytes_asked_for() {
        let f = TempFile::new("reads-exact", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let file = File::open(f.path()).unwrap();
        assert_eq!(pread(&file, 2, 4), Some(vec![2, 3, 4, 5]));
    }

    #[test]
    fn pread_is_none_past_the_end_of_the_file() {
        let f = TempFile::new("reads-past-end", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let file = File::open(f.path()).unwrap();
        assert_eq!(pread(&file, 8, 4), None);
    }

    #[test]
    fn pread_upto_gives_the_bytes_up_to_the_end_of_the_file() {
        let f = TempFile::new("reads-upto", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let file = File::open(f.path()).unwrap();
        assert_eq!(pread_upto(&file, 8, 4), Some(vec![8, 9]));
    }

    #[test]
    fn head_reads_the_id_the_size_and_where_the_body_starts() {
        let f = TempFile::new("reads-head", &element(TIMESTAMP, &[7, 7, 7]));
        let file = File::open(f.path()).unwrap();
        assert_eq!(head(&file, 0), Some((TIMESTAMP, 3, 9)));
    }

    #[test]
    fn head_reads_an_element_whose_header_ends_the_file() {
        // Ten bytes in all: the element's header is shorter than the 12 bytes read.
        let f = TempFile::new("reads-head-tail", &element(TIMESTAMP, &[7]));
        let file = File::open(f.path()).unwrap();
        assert_eq!(head(&file, 0), Some((TIMESTAMP, 1, 9)));
    }

    #[test]
    fn head_is_none_past_the_end_of_the_file() {
        let f = TempFile::new("reads-head-past-end", &element(TIMESTAMP, &[7]));
        let file = File::open(f.path()).unwrap();
        assert_eq!(head(&file, 100), None);
    }

    #[test]
    fn parallel_gives_each_offset_its_own_value_in_the_order_asked() {
        assert_eq!(parallel(&[5, 1, 3], |offset| offset * 2), vec![Some(10), Some(2), Some(6)]);
    }

    #[test]
    fn parallel_gives_nothing_for_no_offsets() {
        assert!(parallel(&[], |offset: u64| offset).is_empty());
    }
}
