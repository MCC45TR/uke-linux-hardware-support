//! Minimal acyclic word graph. Children are written before their parents.
//! Equal suffix languages share a node, even under unrelated prefixes.
//! A node stores (number of words << 1 | accepts empty suffix), followed by
//! ordered (Unicode scalar, child offset) pairs. Counts preserve lexical rank.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::ptr::NonNull;

struct Mapping {
    ptr: NonNull<u8>,
    len: usize,
}

// SAFETY: the only access is through immutable slices. Both the kernel
// seals and the mapping protection forbid writes. Drop needs exclusive ownership.
unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}

impl Mapping {
    fn new(bytes: &[u8]) -> io::Result<Self> {
        // SAFETY: valid NUL-terminated name. The returned descriptor is ours.
        let fd = unsafe {
            libc::memfd_create(
                c"uke-dawg".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful memfd_create, unique ownership.
        let mut file = unsafe { File::from_raw_fd(fd) };
        file.write_all(bytes)?;
        // Never map a mutable user cache. Sealing also prevents truncation
        // while any worker still holds a read-only view.
        let seals =
            libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_WRITE | libc::F_SEAL_SEAL;
        // SAFETY: valid descriptor and integer argument to F_ADD_SEALS.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_ADD_SEALS, seals) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let len = bytes.len();
        // SAFETY: the file is sealed, fully initialized and exactly len bytes.
        let data = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if data == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let Some(ptr) = NonNull::new(data.cast()) else {
            // SAFETY: discard this successful but unusable mapping.
            unsafe {
                libc::munmap(data, len);
            }
            return Err(io::Error::other("null mapping"));
        };
        Ok(Self { ptr, len })
    }
    fn bytes(&self) -> &[u8] {
        // SAFETY: immutable for the mapping's lifetime, unmapped only on drop.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: exactly the region returned by mmap, with no live borrows.
        unsafe {
            libc::munmap(self.ptr.as_ptr().cast(), self.len);
        }
    }
}

fn put(out: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

// Only the in-process builder supplies this format.
fn take(bytes: &[u8], at: &mut usize) -> usize {
    let mut n = 0;
    let mut shift = 0;
    loop {
        let b = bytes[*at];
        *at += 1;
        n |= usize::from(b & 127) << shift;
        if b < 128 {
            return n;
        }
        shift += 7;
    }
}

#[derive(Default)]
struct Builder {
    bytes: Vec<u8>,
    // Hash the canonical encoding. Compare bytes on collisions, never merge
    // states on a hash alone.
    nodes: HashMap<Vec<u8>, usize>,
    scratch: Vec<Vec<u8>>,
}

impl Builder {
    fn build(&mut self, words: &[&str], depth: usize) -> usize {
        let terminal = words[0].len() == depth;
        // All suffix-free endings lead to the same accepting sink.
        if terminal && words.len() == 1 {
            if self.bytes.is_empty() {
                self.bytes.push(3);
            }
            return 0;
        }
        let mut state = self.scratch.pop().unwrap_or_default();
        state.clear();
        put(&mut state, words.len() * 2 + usize::from(terminal));
        let mut rest = &words[usize::from(terminal)..];
        while let Some(first) = rest.first() {
            let ch = first[depth..].chars().next().unwrap();
            let n = rest
                .iter()
                .take_while(|w| w[depth..].starts_with(ch))
                .count();
            put(&mut state, ch as usize);
            put(&mut state, self.build(&rest[..n], depth + ch.len_utf8()));
            rest = &rest[n..];
        }
        if let Some(&pos) = self.nodes.get(&state) {
            self.scratch.push(state);
            return pos;
        }
        let pos = self.bytes.len();
        self.bytes.extend_from_slice(&state);
        self.nodes.insert(state, pos);
        pos
    }
}

#[derive(Default)]
pub(super) struct Graph {
    mapped: Option<Mapping>,
    fallback: Vec<u8>,
    root: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Node {
    pos: usize,
    terminal: bool,
    pub rank: usize,
    pub count: usize,
}

impl Graph {
    pub fn new(words: &[&str]) -> Self {
        if words.is_empty() {
            return Self::default();
        }
        let mut builder = Builder {
            bytes: Vec::with_capacity(words.len() * 4),
            nodes: HashMap::with_capacity(words.len() / 2),
            ..Builder::default()
        };
        let root = builder.build(words, 0);
        drop(builder.nodes);
        let mapped = Mapping::new(&builder.bytes).ok();
        let fallback = if mapped.is_some() {
            Vec::new()
        } else {
            builder.bytes
        };
        Self {
            mapped,
            fallback,
            root,
        }
    }
    fn data(&self) -> &[u8] {
        self.mapped
            .as_ref()
            .map_or(self.fallback.as_slice(), Mapping::bytes)
    }
    fn node(&self, mut pos: usize, rank: usize) -> Node {
        let code = take(self.data(), &mut pos);
        Node {
            pos,
            terminal: code & 1 != 0,
            rank,
            count: code >> 1,
        }
    }
    fn children(&self, node: Node) -> impl Iterator<Item = (char, Node)> + '_ {
        let mut pos = node.pos;
        let mut rank = node.rank + usize::from(node.terminal);
        let data = self.data();
        std::iter::from_fn(move || {
            if rank == node.rank + node.count {
                return None;
            }
            let c = char::from_u32(take(data, &mut pos) as u32).unwrap();
            let child = self.node(take(data, &mut pos), rank);
            rank += child.count;
            Some((c, child))
        })
    }
    pub fn roots(&self) -> impl Iterator<Item = (char, Node)> + '_ {
        let data = self.data();
        let root = (!data.is_empty()).then(|| self.node(self.root, 0));
        root.into_iter().flat_map(|node| self.children(node))
    }
    fn prefix(&self, prefix: &str) -> Option<Node> {
        if self.data().is_empty() {
            return None;
        }
        let mut node = self.node(self.root, 0);
        for letter in prefix.chars() {
            node = self.children(node).find(|(c, _)| *c == letter)?.1;
        }
        Some(node)
    }
    pub fn contains(&self, word: &str) -> bool {
        self.prefix(word).is_some_and(|node| node.terminal)
    }
    pub fn visit(
        &self,
        node: Node,
        path: &mut String,
        emit: &mut impl FnMut(usize, &str) -> bool,
    ) -> bool {
        if node.terminal && !emit(node.rank, path) {
            return false;
        }
        for (letter, child) in self.children(node) {
            path.push(letter);
            let more = self.visit(child, path, emit);
            path.pop();
            if !more {
                return false;
            }
        }
        true
    }
    pub fn complete(&self, prefix: &str, mut emit: impl FnMut(usize, &str) -> bool) {
        if let Some(node) = self.prefix(prefix) {
            self.visit(node, &mut prefix.to_owned(), &mut emit);
        }
    }
    pub fn word(&self, rank: usize) -> String {
        let mut result = String::new();
        let mut node = self.node(self.root, 0);
        loop {
            if node.terminal && rank == node.rank {
                return result;
            }
            let (c, next) = self
                .children(node)
                .find(|(_, child)| rank < child.rank + child.count)
                .unwrap();
            result.push(c);
            node = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_suffixes_keep_independent_ranks() {
        let words = ["a", "an", "anna", "b", "bn", "bnna", "ç", "çn", "çnna"];
        let graph = Graph::new(&words);
        let nodes: Vec<_> = graph.roots().map(|(_, node)| node).collect();
        assert!(nodes.iter().all(|n| n.pos == nodes[0].pos));
        assert!(graph.mapped.is_some());
        for (rank, word) in words.iter().enumerate() {
            assert!(graph.contains(word));
            assert_eq!(graph.word(rank), *word);
        }
        let mut matches = vec![];
        graph.complete("çn", |i, _| {
            matches.push(i);
            true
        });
        assert_eq!(matches, [7, 8]);
        assert!(!graph.contains("çnn"));
        assert!(!Graph::default().contains(""));
    }
}
