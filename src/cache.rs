//! A per-source snapshot of passing, deterministic tests. The cache stores
//! only fingerprints. It cannot execute cached binaries or supply diagnostics.
//! We always parse and check the entire source before consulting the cache.
use crate::{
    ast::{Program, Span},
    graph::{Definition, Graph},
    native::{self, Case, TestReport},
};
use blake3::{Hash, Hasher};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

fn home() -> Option<PathBuf> {
    env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            if cfg!(windows) {
                return env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute());
            }
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".cache"))
        })
}

fn file_for(path: &Path, release: bool) -> Option<PathBuf> {
    let source = path.canonicalize().ok()?;
    let id = blake3::hash(source.as_os_str().as_encoded_bytes());
    let mode = if release { "release" } else { "dev" };
    Some(
        home()?
            .join("scythe/tests-v1")
            .join(format!("{id}-{mode}.passes")),
    )
}

/// Hash the actual compiler (including its embedded runtime) and the selected
/// linker driver. Missing tools always fall through to a real build.
fn context(release: bool) -> Option<Hasher> {
    let clang = native::clang();
    let driver = if Path::new(&clang).is_absolute() {
        PathBuf::from(&clang)
    } else {
        env::split_paths(&env::var_os("PATH")?)
            .map(|p| p.join(&clang))
            .find(|p| p.is_file())?
    };
    let mut key = Hasher::new();
    key.update(b"scythe-pure-tests-v1").update(&[release as u8]);
    for path in [env::current_exe().ok()?, driver] {
        let path = path.canonicalize().ok()?;
        if !path.is_file() {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if path.metadata().ok()?.permissions().mode() & 0o111 == 0 {
                return None;
            }
        }
        let mut file = Hasher::new();
        file.update_reader(fs::File::open(&path).ok()?).ok()?;
        key.update(file.finalize().as_bytes());
        key.update(blake3::hash(path.as_os_str().as_encoded_bytes()).as_bytes());
    }
    for name in ["PATH", "LD_LIBRARY_PATH", "LIBRARY_PATH", "SCYTHE_CLANG"] {
        let value = env::var_os(name).unwrap_or_default();
        key.update(blake3::hash(value.as_encoded_bytes()).as_bytes());
    }
    Some(key)
}

fn digest(source: &str, span: Span) -> Hash {
    blake3::hash(&source.as_bytes()[span.start..span.end])
}

fn pure(graph: &Graph<'_>, owner: Definition) -> bool {
    graph
        .calls(owner)
        .iter()
        .all(|call| call.function.is_some() || crate::check::is_pure_builtin(call.name))
}

/// A reachable body change invalidates a test even when the function's
/// signature is unchanged. Cycles are handled by the graph's iterative walk.
fn keys(program: &Program, source: &str, context: &Hasher) -> Vec<Option<Hash>> {
    // A type layout change can affect a transitive call even if the
    // corresponding function source is identical. Invalidate conservatively.
    let mut context = context.clone();
    for def in &program.structs {
        context.update(digest(source, def.span).as_bytes());
    }
    let graph = Graph::new(program);
    let functions: Vec<_> = program
        .functions
        .iter()
        .enumerate()
        .map(|(i, f)| pure(&graph, Definition::Function(i)).then(|| digest(source, f.span)))
        .collect();
    program
        .tests
        .iter()
        .enumerate()
        .map(|(i, test)| {
            let root = Definition::Test(i);
            if !pure(&graph, root) {
                return None;
            }
            let mut key = context.clone();
            key.update(digest(source, test.span).as_bytes());
            for f in graph.reachable([root]) {
                key.update(functions[f]?.as_bytes());
            }
            Some(key.finalize())
        })
        .collect()
}

// A checksum protects against torn writes and accidental corruption. This
// directory is trusted user storage, not a cache shared between users.
fn load(file: &Path) -> Option<HashSet<Hash>> {
    let mut bytes = Vec::new();
    let f = fs::File::open(file).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    f.take(16 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    if bytes.len() < 32 || bytes.len() % 32 != 0 {
        return None;
    }
    let (checksum, records) = bytes.split_at(32);
    if checksum != blake3::hash(records).as_bytes() {
        return None;
    }
    Some(
        records
            .chunks_exact(32)
            .map(|record| Hash::from_bytes(record.try_into().unwrap()))
            .collect(),
    )
}

fn save(file: &Path, passes: impl Iterator<Item = Hash>) -> io::Result<()> {
    let parent = file.parent().unwrap();
    fs::create_dir_all(parent)?;
    let mut bytes = Vec::new();
    for pass in passes {
        bytes.extend_from_slice(pass.as_bytes());
    }
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(blake3::hash(&bytes).as_bytes())?;
    staged.write_all(&bytes)?;
    staged.persist(file).map_err(|e| e.error)?;
    Ok(())
}

/// Select the tests to compile only after validating all dependencies. Reaper
/// bypasses this entry entirely because it needs observed expression hits.
pub fn test(
    path: &Path,
    mut program: Program,
    source: &str,
    release: bool,
    clean: bool,
) -> io::Result<TestReport> {
    if program.tests.is_empty()
        || env::var_os("LD_PRELOAD").is_some()
        || env::var_os("LD_AUDIT").is_some()
    {
        return native::tests(&program, source, release);
    }
    let (Some(file), Some(ctx)) = (file_for(path, release), context(release)) else {
        return native::tests(&program, source, release);
    };
    let keys = keys(&program, source, &ctx);
    let previous = if clean {
        HashSet::new()
    } else {
        load(&file).unwrap_or_default()
    };
    let mut slots = Vec::with_capacity(keys.len());
    let all = std::mem::take(&mut program.tests);
    for (test, key) in all.into_iter().zip(&keys) {
        if key.is_some_and(|h| previous.contains(&h)) {
            slots.push(Some(Case {
                name: test.name.text,
                status: 0,
                cached: true,
                stdout: String::new(),
                stderr: String::new(),
                coverage: 0,
            }));
        } else {
            slots.push(None);
            program.tests.push(test);
        }
    }
    let mut fresh = native::tests(&program, source, release)?.cases.into_iter();
    let cases: Vec<_> = slots
        .into_iter()
        .map(|slot| slot.unwrap_or_else(|| fresh.next().unwrap()))
        .collect();
    // Never store a failure or a test with effects. A read-only cache is
    // optional. Failure to save must not hide the actual test outcome.
    if !program.tests.is_empty() && keys.iter().any(Option::is_some) {
        let passes = keys
            .into_iter()
            .zip(&cases)
            .filter(|(_, case)| case.status == 0)
            .filter_map(|(k, _)| k);
        let _ = save(&file, passes);
    }
    Ok(TestReport { cases })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids(source: &str) -> Vec<Option<Hash>> {
        keys(&crate::analyze(source).unwrap(), source, &Hasher::new())
    }
    #[test]
    fn recursive_closure_and_transitive_effects() {
        let src = r#"fn a(n:int) -> int { if n == 0 {return 1} return b(n-1) }
                      fn b(n:int) -> int {return a(n)}
                      fn side() -> int {print("text"); return 0}
                      test "recursive" {assert a(2) == 1}
                      test "independent" {assert min(0,1) == 0}
                      test "output" {assert side() == 0}
                      test "input" {read_int()}
                      test "random" {random(5)}"#;
        let before = ids(src);
        let after = ids(&src.replace("return a(n)", "return a(n) + 1"));
        assert_ne!(before[0], after[0]);
        assert_eq!(before[1], after[1]);
        assert!(before[..2].iter().all(Option::is_some));
        assert!(before[2..].iter().all(Option::is_none));
        assert_eq!(before, ids(&format!("// new heading\n{src}")));
    }
}
