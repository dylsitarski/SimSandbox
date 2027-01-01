//! The calls made of a program that keeps more than its states and cannot
//! hand it over (ADR 0126 point 5, `"memory": "replayed"`): noted beside
//! the run, so that the program, started again and given the same calls,
//! is where it was.

use sha2::{Digest, Sha256};

/// How much may be noted before the recording says ([`Notes::most`]).
const MOST: usize = 64 << 20;

/// The calls made, each as long: what was passed, then its answer's hash.
/// Going back and on otherwise begins another branch.
#[derive(Debug)]
pub(crate) struct Notes {
    /// Numbers a call passes, and one for its answer.
    width: usize,
    branches: Vec<Branch>,
    /// How many bytes they may take.
    pub most: usize,
    /// Whether an answer that differs from the first time's is an error.
    pub exact: bool,
}

#[derive(Debug, Default)]
struct Branch {
    /// The branch it leaves, and after how many calls from the start.
    from: usize,
    begins: usize,
    words: Vec<u64>,
    /// Dropped, as nothing goes back to it.
    gone: bool,
}

/// After how many calls, and on which branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    pub branch: usize,
    pub count: usize,
}

/// What came of noting a call.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Noted {
    At(Place),
    /// There is no room: where the program is from now on is not known.
    Full,
    /// It answered something else than the first time.
    Differs,
}

/// A hash of an answer, the same for every NaN.
pub(crate) fn hash(answer: &[u8]) -> u64 {
    let mut h = Sha256::new();
    for b in answer.as_chunks::<8>().0 {
        let v = f64::from_le_bytes(*b);
        h.update(if v.is_nan() {
            f64::NAN.to_le_bytes()
        } else {
            *b
        });
    }
    let first: [u8; 8] = h.finalize()[..8].try_into().expect("it is longer");
    u64::from_le_bytes(first)
}

impl Notes {
    /// For calls that pass `passed` numbers.
    pub fn new(passed: usize, exact: bool) -> Self {
        Self {
            width: passed + 1,
            branches: vec![Branch::default()],
            most: MOST,
            exact,
        }
    }

    pub fn bytes(&self) -> usize {
        8 * self.branches.iter().map(|b| b.words.len()).sum::<usize>()
    }

    fn held(&self, b: &Branch) -> usize {
        b.words.len() / self.width
    }

    /// Whether `at` is a place in them.
    pub fn has(&self, at: Place) -> bool {
        (self.branches.get(at.branch))
            .is_some_and(|b| !b.gone && at.count >= b.begins && at.count <= b.begins + self.held(b))
    }

    /// Call number `k` on the way to `at`'s branch: what it passed, and
    /// its answer's hash.
    pub fn call(&self, at: Place, k: usize) -> Option<(&[u64], u64)> {
        let mut b = &self.branches[at.branch];
        while k < b.begins {
            b = &self.branches[b.from];
        }
        let start = (k - b.begins) * self.width;
        let words = b.words.get(start..start + self.width)?;
        let (answer, passed) = words.split_last()?;
        Some((passed, *answer))
    }

    /// Note a call made at `at`.
    pub fn note(&mut self, at: Place, passed: &[u64], answer: u64) -> Noted {
        debug_assert_eq!(passed.len() + 1, self.width);
        let mut at = at;
        if let Some((before, first)) = self.call(at, at.count) {
            if before == passed {
                if first == answer {
                    return Noted::At(Place {
                        count: at.count + 1,
                        ..at
                    });
                }
                if self.exact {
                    return Noted::Differs;
                }
            }
            self.branches.push(Branch {
                from: at.branch,
                begins: at.count,
                ..Branch::default()
            });
            at.branch = self.branches.len() - 1;
        }
        if self.bytes() + 8 * self.width > self.most {
            self.prune(at);
            if self.bytes() + 8 * self.width > self.most {
                return Noted::Full;
            }
        }
        let words = &mut self.branches[at.branch].words;
        words.extend_from_slice(passed);
        words.push(answer);
        at.count += 1;
        Noted::At(at)
    }

    /// Drop what does not lead to `at`: a run taken back and gone on with
    /// otherwise goes to no later time of the first.
    fn prune(&mut self, at: Place) {
        let mut on = vec![None; self.branches.len()];
        let (mut b, mut until) = (at.branch, at.count);
        loop {
            on[b] = Some(until);
            if self.branches[b].begins == 0 {
                break;
            }
            (b, until) = (self.branches[b].from, self.branches[b].begins);
        }
        let width = self.width;
        for (b, until) in self.branches.iter_mut().zip(on) {
            match until {
                Some(u) => b.words.truncate((u - b.begins) * width),
                None => b.gone = true,
            }
            if b.gone {
                b.words.clear();
            }
            b.words.shrink_to_fit();
        }
    }

    /// The calls up to `at`, one after the other.
    pub fn up_to(&self, at: Place) -> Vec<u64> {
        let mut all = Vec::with_capacity(at.count * self.width);
        for (passed, answer) in (0..at.count).map_while(|k| self.call(at, k)) {
            all.extend_from_slice(passed);
            all.push(answer);
        }
        all
    }

    /// Notes of `words`, as [`Notes::up_to`] gave them, and where they end.
    /// They may be another machine's, so an answer may differ.
    pub fn of(passed: usize, words: Vec<u64>) -> Option<(Self, Place)> {
        let mut n = Self::new(passed, false);
        let count = words.len() / n.width;
        n.most = n.most.max(16 * words.len());
        let whole = count * n.width == words.len();
        n.branches[0].words = words;
        whole.then_some((n, Place { branch: 0, count }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Place = Place {
        branch: 0,
        count: 0,
    };

    /// Note calls passing each of `passed`, answered with ten times it.
    fn made(n: &mut Notes, mut at: Place, passed: &[u64]) -> Place {
        for p in passed {
            at = match n.note(at, &[*p], 10 * p) {
                Noted::At(at) => at,
                other => panic!("{p}: {other:?}"),
            };
        }
        at
    }

    fn all(n: &Notes, at: Place) -> Vec<u64> {
        let words = n.up_to(at);
        words.chunks(2).map(|c| c[0]).collect()
    }

    #[test]
    fn going_back_and_on_otherwise_keeps_both_ways() {
        let mut n = Notes::new(1, true);
        let end = made(&mut n, START, &[1, 2, 3, 4]);
        let held = n.bytes();
        // The same again is noted once.
        let back = Place { count: 2, ..end };
        assert_eq!(made(&mut n, back, &[3, 4]), end);
        assert_eq!(n.bytes(), held);
        let other = made(&mut n, back, &[7, 8, 9]);
        let third = made(&mut n, Place { count: 4, ..other }, &[5]);
        assert_eq!(all(&n, end), [1, 2, 3, 4]);
        assert_eq!(all(&n, other), [1, 2, 7, 8, 9]);
        assert_eq!(all(&n, third), [1, 2, 7, 8, 5]);
        assert!(n.has(other) && !n.has(Place { count: 6, ..other }));
        // What does not lead there goes as the room ends.
        n.most = n.bytes();
        let on = made(&mut n, third, &[6]);
        assert_eq!(all(&n, on), [1, 2, 7, 8, 5, 6]);
        assert!(!n.has(end));
        n.most = n.bytes();
        assert_eq!(n.note(on, &[1], 1), Noted::Full);
        let (copy, at) = Notes::of(1, n.up_to(on)).unwrap();
        assert_eq!(all(&copy, at), all(&n, on));
        assert!(Notes::of(1, vec![1, 2, 3]).is_none());
    }

    #[test]
    fn another_answer_is_an_error_only_where_it_is_exact() {
        for exact in [true, false] {
            let mut n = Notes::new(1, exact);
            let end = made(&mut n, START, &[1, 2]);
            let back = Place { count: 1, ..end };
            match n.note(back, &[2], 5) {
                Noted::Differs => assert!(exact),
                Noted::At(at) => {
                    assert!(!exact);
                    assert_eq!(n.call(at, 1), Some((&[2][..], 5)));
                    assert_eq!(n.call(end, 1), Some((&[2][..], 20)));
                }
                Noted::Full => panic!(),
            }
        }
    }
}
