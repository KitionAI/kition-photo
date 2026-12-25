//! Min cut of an 8-connected grid where nearly every pixel has a small cost of being foreground
//! and the seeds hold the foreground (Quick Selection): the push-relabel method (Goldberg &
//! Tarjan, "A New Approach to the Maximum-Flow Problem", JACM 1988) with labels counted anew now
//! and then (Cherkassky & Goldberg, "On Implementing the Push-Relabel Method for the Maximum Flow
//! Problem", Algorithmica 1997).
//!
//! The augmenting paths of [`super::maxflow`] carry each pixel's cost to the seeds one path at a
//! time, every path as long as the pixel is far. Here a pass ([`Grid::pass`]) visits the pixels
//! once, the farthest first, and hands their costs on towards the seeds: what a pixel hands on
//! gathers the costs of everything behind it, so the first pass carries nearly all there is. The
//! few pixels left behind a narrow way then look for another one themselves ([`Grid::detours`]),
//! until that has taken about as long as counting the labels anew.
//!
//! The result is the same cut: a pixel is foreground when the seeds still reach it, the smallest
//! foreground of all the minimum cuts, as [`super::maxflow::Graph::in_source`] has it.

use std::collections::VecDeque;

/// Residual capacities (and costs still to carry) at or below this count as none, as
/// [`super::maxflow`]'s.
const EPS: f32 = 1e-5;
const REST: f32 = 1e-6;
/// The pixels left take detours once they are fewer than this part of those walked over, for as
/// many steps.
const FEW: usize = 4;

/// Column and row steps to the 8 neighbours: direction `d ^ 4` leads back.
const STEPS: [(isize, isize); 8] = [(1, 0), (0, 1), (1, 1), (-1, 1), (-1, 0), (0, -1), (-1, -1), (1, -1)];

/// The grid, one pixel wider on every side (those pixels have no links).
pub(super) struct Grid {
    w: usize,
    /// The free pixels' places, the only ones that take part.
    free: Vec<u32>,
    /// What each pixel can still pass to each neighbour.
    caps: Vec<[f32; 8]>,
    /// Cost still to be carried to the seeds.
    rest: Vec<f32>,
    /// What the pixel can still hand to the seeds itself.
    seeds: Vec<f32>,
    /// The pixels with any of that.
    shore: Vec<u32>,
    /// `base` and the links to the seeds along pixels that still pass something on; at or below
    /// `base` for a pixel the last walk did not reach.
    label: Vec<u32>,
    base: u32,
    /// How many pixels, of those the seeds may still reach, have something to carry.
    left: usize,
    offsets: [isize; 8],
}

impl Grid {
    pub(super) fn new(w: usize, h: usize) -> Self {
        let wide = w + 2;
        let n = wide * (h + 2);
        Self {
            w,
            free: Vec::new(),
            caps: vec![[0.0; 8]; n],
            rest: vec![0.0; n],
            seeds: vec![0.0; n],
            shore: Vec::new(),
            label: vec![0; n],
            base: 0,
            left: 0,
            offsets: STEPS.map(|(x, y)| y * wide as isize + x),
        }
    }

    fn at(&self, x: usize, y: usize) -> usize {
        (y + 1) * (self.w + 2) + x + 1
    }

    /// A free pixel: being foreground costs `cost` in all, less when negative.
    pub(super) fn free(&mut self, x: usize, y: usize, cost: f32) {
        let i = self.at(x, y);
        self.free.push(i as u32);
        self.rest[i] = cost.max(0.0);
        self.seeds[i] = (-cost).max(0.0);
    }

    /// Two free neighbours: (`x`, `y`) and the one in direction `d` (0 to 3) cost `cost` apart.
    pub(super) fn link(&mut self, x: usize, y: usize, d: usize, cost: f32) {
        let i = self.at(x, y);
        self.caps[i][d] = cost;
        let j = i.wrapping_add_signed(self.offsets[d]);
        self.caps[j][d ^ 4] = cost;
    }

    /// Carries what can be carried to the seeds; whether (`x`, `y`) is foreground is then
    /// [`Grid::foreground`].
    pub(super) fn solve(&mut self) {
        self.shore = self.free.iter().copied().filter(|i| self.seeds[*i as usize] > EPS).collect();
        self.left = self.free.iter().filter(|i| self.rest[**i as usize] > REST).count();
        let mut walked = Vec::with_capacity(self.free.len());
        loop {
            self.walk(&mut walked);
            if self.left == 0 {
                return;
            }
            self.pass(&walked);
            // The next walk's labels lie above all of this one's.
            let mut top = walked.last().map_or(self.base, |i| self.label[*i as usize]);
            if self.left > 0 && self.left < walked.len() / FEW {
                top = top.max(self.detours(&walked));
                // Some may be cut off for good by now; the walk finds which. At least one more pass.
                self.left = walked.iter().filter(|i| self.rest[**i as usize] > REST).count().max(1);
            }
            self.base = top;
        }
    }

    /// Labels the pixels with their number of links to the seeds, outwards from those, as far as
    /// the ones with something to carry are (all of them, when none has): `walked`, in that order.
    /// `left` is then how many of those the seeds still reach.
    fn walk(&mut self, walked: &mut Vec<u32>) {
        let wanted = if self.left == 0 { usize::MAX } else { self.left };
        let mut found = 0;
        let seeds = &self.seeds;
        self.shore.retain(|i| seeds[*i as usize] > EPS);
        for i in &self.shore {
            self.label[*i as usize] = self.base + 1;
            found += usize::from(self.rest[*i as usize] > REST);
        }
        walked.clear();
        walked.extend_from_slice(&self.shore);
        let mut next = 0;
        while found < wanted {
            let Some(i) = walked.get(next) else { break };
            next += 1;
            let i = *i as usize;
            let label = self.label[i] + 1;
            for (d, offset) in self.offsets.iter().enumerate() {
                let j = i.wrapping_add_signed(*offset);
                if self.label[j] <= self.base && self.caps[j][d ^ 4] > EPS {
                    self.label[j] = label;
                    found += usize::from(self.rest[j] > REST);
                    walked.push(j as u32);
                }
            }
        }
        self.left = found;
    }

    /// Every pixel hands on what it has to its neighbours one link nearer to the seeds, as far as
    /// they take it, the farthest pixels first.
    fn pass(&mut self, walked: &[u32]) {
        for i in walked.iter().rev() {
            let i = *i as usize;
            if self.rest[i] > REST {
                let nearer = self.label[i] - 1;
                self.hand_on(i, nearer, &mut |_| {});
                self.left -= usize::from(self.rest[i] <= REST);
            }
        }
    }

    /// The pixels with something left hand it to any neighbour nearer to the seeds, and one that
    /// has none counts itself one link farther than its nearest way on. Ends when nothing is left
    /// or enough steps are done; answers the highest label given.
    fn detours(&mut self, walked: &[u32]) -> u32 {
        let mut turn: VecDeque<u32> = walked.iter().rev().copied().filter(|i| self.rest[*i as usize] > REST).collect();
        let (mut top, mut steps) = (0, walked.len() / FEW);
        while let Some(i) = turn.pop_front() {
            let i = i as usize;
            loop {
                let nearest = self.hand_on(i, self.base, &mut |j| turn.push_back(j));
                if self.rest[i] <= REST || nearest == u32::MAX {
                    break;
                }
                self.label[i] = nearest + 1;
                top = top.max(nearest + 1);
                steps = steps.saturating_sub(1);
                if steps == 0 {
                    return top;
                }
            }
        }
        top
    }

    /// Hands what pixel `i` has to the seeds beside it and to its neighbours labelled `from` or
    /// above and below itself, as far as they take it; `woken` hears of those that had nothing.
    /// Answers the lowest label that still takes something (`u32::MAX`: none).
    fn hand_on(&mut self, i: usize, from: u32, woken: &mut impl FnMut(u32)) -> u32 {
        let mut rest = self.rest[i];
        let mut nearest = u32::MAX;
        if self.seeds[i] > EPS {
            let given = rest.min(self.seeds[i]);
            self.seeds[i] -= given;
            rest -= given;
            if self.seeds[i] > EPS {
                nearest = self.base;
            }
        }
        for (d, offset) in self.offsets.iter().enumerate() {
            if rest <= REST {
                break;
            }
            let cap = self.caps[i][d];
            let j = i.wrapping_add_signed(*offset);
            let label = self.label[j];
            if cap <= EPS || label <= self.base || label < from {
                continue;
            }
            if label >= self.label[i] {
                nearest = nearest.min(label);
                continue;
            }
            let given = rest.min(cap);
            self.caps[i][d] = cap - given;
            self.caps[j][d ^ 4] += given;
            rest -= given;
            let had = self.rest[j];
            self.rest[j] = had + given;
            if had <= REST && had + given > REST {
                self.left += 1;
                woken(j as u32);
            }
            if cap - given > EPS {
                nearest = nearest.min(label);
            }
        }
        self.rest[i] = rest;
        nearest
    }

    pub(super) fn foreground(&self, x: usize, y: usize) -> bool {
        self.label[self.at(x, y)] > self.base
    }
}
