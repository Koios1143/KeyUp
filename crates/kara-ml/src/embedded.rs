//! Files embedded by build.rs.
include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

pub fn worker_file(rel: &str) -> Option<&'static [u8]> {
    WORKER_FILES.iter().find(|(p, _)| *p == rel).map(|(_, b)| *b)
}
