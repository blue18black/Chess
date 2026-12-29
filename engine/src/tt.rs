//! 置換表。1つの場所に「深さ優先」と「常に上書き」の2枠を持つ。
use crate::position::Move;
use crate::search::MATE_BOUND;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Bound {
    #[default]
    None,
    Upper,
    Lower,
    Exact,
}

#[derive(Clone, Copy, Default)]
struct Entry {
    key: u64,
    mv: Move,
    score: i16,
    depth: i8,
    bound: Bound,
    age: u8,
}

pub struct Hit {
    pub mv: Move,
    pub score: i32,
    pub depth: i32,
    pub bound: Bound,
}

pub struct Table {
    buckets: Vec<[Entry; 2]>,
    age: u8,
}

impl Table {
    pub fn new(mb: usize) -> Table {
        let want = (mb.max(1) << 20) / std::mem::size_of::<[Entry; 2]>();
        let len = if want.is_power_of_two() { want } else { want.next_power_of_two() / 2 };
        Table { buckets: vec![[Entry::default(); 2]; len], age: 0 }
    }
    pub fn clear(&mut self) {
        self.buckets.fill([Entry::default(); 2]);
        self.age = 0;
    }
    pub fn new_search(&mut self) {
        self.age = self.age.wrapping_add(1);
    }
    fn index(&self, key: u64) -> usize {
        key as usize & (self.buckets.len() - 1)
    }

    pub fn probe(&self, key: u64, ply: usize) -> Option<Hit> {
        let e = self.buckets[self.index(key)].iter().find(|e| e.key == key && e.bound != Bound::None)?;
        // 詰みの点数は「この局面から何手」で保存してあるので、「根から何手」に戻す
        let mut score = e.score as i32;
        if score >= MATE_BOUND {
            score -= ply as i32;
        } else if score <= -MATE_BOUND {
            score += ply as i32;
        }
        Some(Hit { mv: e.mv, score, depth: e.depth as i32, bound: e.bound })
    }

    pub fn store(&mut self, key: u64, ply: usize, mut mv: Move, score: i32, depth: i32, bound: Bound) {
        let age = self.age;
        let i = self.index(key);
        let bucket = &mut self.buckets[i];
        if mv == Move::NONE {
            // 最善手が分からないときは、以前の手を残す
            if let Some(old) = bucket.iter().find(|e| e.key == key) {
                mv = old.mv;
            }
        }
        let score = if score >= MATE_BOUND {
            score + ply as i32
        } else if score <= -MATE_BOUND {
            score - ply as i32
        } else {
            score
        };
        let deep = &bucket[0];
        let slot = !(deep.key == key || deep.age != age || depth >= deep.depth as i32) as usize;
        if slot == 0 && bucket[0].key != key {
            bucket[1] = bucket[0];
        } else if slot == 0 && bucket[1].key == key {
            bucket[1] = Entry::default();
        }
        bucket[slot] =
            Entry { key, mv, score: score as i16, depth: depth.min(127) as i8, bound, age };
    }

    /// 今回の探索で使われた割合（千分率、先頭の一部からの推定）。
    pub fn usage_permille(&self) -> usize {
        let n = self.buckets.len().min(500);
        let used = self.buckets[..n]
            .iter()
            .flatten()
            .filter(|e| e.bound != Bound::None && e.age == self.age)
            .count();
        used * 1000 / (n * 2)
    }
}
