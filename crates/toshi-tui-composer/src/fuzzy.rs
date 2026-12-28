//! Case-insensitive fuzzy subsequence matching with match positions, for pickers, completion and history
//! search.

/// Result of fuzzy-matching a single query token against a candidate string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyMatch {
    /// Higher score ranks earlier.
    pub score: i32,
    /// Sorted 0-based character indices in the candidate that matched the query.
    pub indices: Vec<usize>,
}

const MAX_FUZZY_DP_QUERY: usize = 64;
const MAX_FUZZY_DP_CAND: usize = 512;

/// Score `query` as a case-insensitive fuzzy subsequence of `candidate`, rewarding prefix starts,
/// word boundaries (`/`, `-`, `_`, `.`, `:`, whitespace, camelCase), and consecutive runs.
/// Returns `None` when `query` is not a subsequence of `candidate`.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let q_chars: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if q_chars.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            indices: Vec::new(),
        });
    }
    let c_orig: Vec<char> = candidate.chars().collect();
    let c_lower: Vec<char> = c_orig
        .iter()
        .map(|&c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let qlen = q_chars.len();
    let clen = c_lower.len();
    if qlen > clen {
        return None;
    }

    // Fast O(N) subsequence rejection before allocating DP tables.
    let mut qi = 0usize;
    for &ch in &c_lower {
        if ch == q_chars[qi] {
            qi += 1;
            if qi == qlen {
                break;
            }
        }
    }
    if qi < qlen {
        return None;
    }

    let boundary: Vec<i32> = (0..clen)
        .map(|j| {
            if j == 0 {
                20
            } else {
                let prev = c_orig[j - 1];
                if matches!(prev, '/' | '-' | '_' | '.' | ':' | ' ' | '\t') {
                    16
                } else if c_orig[j].is_uppercase() && !prev.is_uppercase() {
                    12
                } else {
                    0
                }
            }
        })
        .collect();

    if qlen > MAX_FUZZY_DP_QUERY || clen > MAX_FUZZY_DP_CAND {
        // Linear greedy fallback for huge inputs.
        let mut indices = Vec::with_capacity(qlen);
        let mut score = 0i32;
        let mut cur = 0usize;
        for (j, &ch) in c_lower.iter().enumerate() {
            if ch == q_chars[cur] {
                score += 10 + boundary[j];
                if let Some(&last) = indices.last()
                    && last + 1 == j
                {
                    score += 14;
                }
                indices.push(j);
                cur += 1;
                if cur == qlen {
                    break;
                }
            }
        }
        return Some(FuzzyMatch { score, indices });
    }

    const NEG_INF: i32 = i32::MIN / 4;
    // dp_score[qi * clen + j]: best score matching q_chars[0..=qi] ending at candidate index j.
    let mut dp_score = vec![NEG_INF; qlen * clen];
    let mut dp_consec = vec![0u16; qlen * clen];
    let mut dp_parent = vec![usize::MAX; qlen * clen];

    for j in 0..clen {
        if c_lower[j] == q_chars[0] {
            dp_score[j] = 10 + boundary[j];
            dp_consec[j] = 1;
        }
    }

    for (i, &q_ch) in q_chars.iter().enumerate().skip(1) {
        let prev_row = (i - 1) * clen;
        let row = i * clen;
        // Track best prior match score adjusted by gap penalty as we sweep left to right.
        let mut best_prev_score = NEG_INF;
        let mut best_prev_idx = usize::MAX;

        for j in i..clen {
            // Candidate `j - 1` becomes eligible as a prior match for `j`.
            let cand_p = dp_score[prev_row + (j - 1)];
            if cand_p > NEG_INF {
                // Compare previous best decayed by 1 step against newly available `j - 1`.
                let decayed = if best_prev_score > NEG_INF {
                    best_prev_score - 1
                } else {
                    NEG_INF
                };
                if cand_p >= decayed {
                    best_prev_score = cand_p;
                    best_prev_idx = j - 1;
                } else {
                    best_prev_score = decayed;
                }
            } else if best_prev_score > NEG_INF {
                best_prev_score -= 1;
            }

            if c_lower[j] != q_ch {
                continue;
            }

            let base = 10 + boundary[j];
            let mut best = NEG_INF;
            let mut best_p = usize::MAX;
            let mut best_c = 1u16;

            // Option A: consecutive match directly after `j - 1`.
            let consec_prev = dp_score[prev_row + (j - 1)];
            if consec_prev > NEG_INF {
                let run = dp_consec[prev_row + (j - 1)].saturating_add(1);
                let bonus = 14 + (i32::from(run) * 4).min(24);
                best = consec_prev + base + bonus;
                best_p = j - 1;
                best_c = run;
            }

            // Option B: non-consecutive jump from best earlier match.
            if best_prev_idx != usize::MAX && best_prev_idx + 1 < j {
                let jump = best_prev_score + base;
                if jump > best {
                    best = jump;
                    best_p = best_prev_idx;
                    best_c = 1;
                }
            }

            if best > NEG_INF {
                dp_score[row + j] = best;
                dp_consec[row + j] = best_c;
                dp_parent[row + j] = best_p;
            }
        }
    }

    let last_row = (qlen - 1) * clen;
    let mut best_end = usize::MAX;
    let mut best_score = NEG_INF;
    for j in (qlen - 1)..clen {
        let s = dp_score[last_row + j];
        if s > best_score {
            best_score = s;
            best_end = j;
        }
    }
    if best_end == usize::MAX {
        return None;
    }

    let mut indices = vec![0usize; qlen];
    let mut cur = best_end;
    for i in (0..qlen).rev() {
        indices[i] = cur;
        cur = dp_parent[i * clen + cur];
    }
    // Contiguous substring bonus, prefix & word-end bonuses (ties preserve catalog order).
    if indices[qlen - 1] - indices[0] + 1 == qlen {
        best_score += 25;
    }
    if indices[0] == 0 {
        best_score += 10;
    }
    let last_idx = indices[qlen - 1];
    if last_idx + 1 == clen
        || matches!(
            c_orig[last_idx + 1],
            '/' | '-' | '_' | '.' | ':' | ' ' | '\t'
        )
    {
        best_score += 8;
    }

    Some(FuzzyMatch {
        score: best_score,
        indices,
    })
}
