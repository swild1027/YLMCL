//! Independent trial / capture files. A normal copy hashes the bytes successfully written;
//! a block clone is verified by reading its private destination.
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

pub fn sha256_file(path: &Path) -> io::Result<String> {
    sha256_file_bytes(path).map(hex::encode)
}

pub fn sha256_file_bytes(path: &Path) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}
/// A backup or restore manifest describes the private file read back from disk.
pub fn copy_verified_sha256(
    source: &Path,
    target: &Path,
    try_clone: bool,
) -> io::Result<(String, bool)> {
    copy_with_evidence(source, target, try_clone, true)
}

pub fn copy_sha256(source: &Path, target: &Path, try_clone: bool) -> io::Result<(String, bool)> {
    copy_with_evidence(source, target, try_clone, false)
}
fn copy_with_evidence(
    source: &Path,
    target: &Path,
    try_clone: bool,
    read_back: bool,
) -> io::Result<(String, bool)> {
    let mut input = File::open(source)?;
    if try_clone {
        match reflink_copy::reflink_file_to_path(&input, target) {
            Ok(()) => return Ok((sha256_file(target)?, true)),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::PermissionDenied
                        | io::ErrorKind::AlreadyExists
                ) =>
            {
                return Err(e)
            }
            Err(_) => {}
        }
    }
    // Some cloning backends may have inspected the source through this handle.
    std::io::Seek::rewind(&mut input)?;
    let mut out = File::create_new(target)?;
    if read_back {
        io::copy(&mut input, &mut out)?;
        out.set_permissions(input.metadata()?.permissions())?;
        drop(out);
        return Ok((sha256_file(target)?, false));
    }
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hash.update(&buf[..n]);
    }
    out.set_permissions(input.metadata()?.permissions())?;
    Ok((hex::encode(hash.finalize()), false))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_copy_is_independent_and_never_replaces_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original");
        let target = dir.path().join("trial");
        std::fs::write(&source, vec![0x52; 131073]).unwrap();
        let (hash, cloned) = copy_sha256(&source, &target, false).unwrap();
        assert!(!cloned);
        assert_eq!(hash, sha256_file(&target).unwrap());
        std::fs::write(&source, "changed").unwrap();
        assert!(copy_sha256(&source, &target, false).is_err());
        assert_eq!(hash, sha256_file(&target).unwrap());
    }

    #[test]
    #[ignore = "requires explicit scratch roots on the volumes being compared"]
    fn independent_materialization_volume_probe() {
        let source_root = std::env::var_os("YLMCL_CLONE_PROBE_SRC").expect("source scratch root");
        let other_root =
            std::env::var_os("YLMCL_CLONE_PROBE_DST").expect("destination scratch root");
        let first = tempfile::tempdir_in(source_root).unwrap();
        let second = tempfile::tempdir_in(other_root).unwrap();
        let source = first.path().join("source");
        let source_bytes = (0..1024 * 1024 + 257)
            .scan(0x560a_b31d_u32, |state, _| {
                *state ^= *state << 13;
                *state ^= *state >> 17;
                *state ^= *state << 5;
                Some(*state as u8)
            })
            .collect::<Vec<_>>();
        std::fs::write(&source, &source_bytes).unwrap();
        let expected = sha256_file(&source).unwrap();
        for (case, directory) in [
            ("same-volume", first.path()),
            ("other-volume", second.path()),
        ] {
            let raw_target = directory.join("raw-clone");
            let direct =
                reflink_copy::reflink_file_to_path(&File::open(&source).unwrap(), raw_target);
            let dest = directory.join("independent-copy");
            let (accepted, cloned) = copy_verified_sha256(&source, &dest, true).unwrap();
            assert_eq!(accepted, expected);
            assert_eq!(std::fs::read(&dest).unwrap(), source_bytes);
            std::fs::write(&dest, b"destination edit").unwrap();
            assert_eq!(sha256_file(&source).unwrap(), expected);
            assert!(copy_verified_sha256(&source, &dest, true).is_err());
            println!("{case}: raw_clone={direct:?}; cloned={cloned}; digest={accepted}; independent=true");
        }
    }
}
