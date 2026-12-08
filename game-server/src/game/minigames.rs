//! Pure rules for the co-op mini-games. No database here, so every rule has a unit test.
use serde_json::{Value, json};

// ---- word relay (A2, B4): four-syllable words, each starting with the previous word's last syllable ----
pub const RELAY_STARTS: [&str; 24] = [
    "고양이밥", "나무그늘", "바람소리", "하늘나라", "구름다리", "별빛축제", "달빛정원", "꽃잎편지", "여름방학", "겨울이불", "가을하늘", "봄나들이",
    "무지개빛", "소나기비", "우산나라", "시계바늘", "기차여행", "바다거북", "눈사람길", "도서관책", "운동장길", "교실창문", "점심시간", "보물지도",
];
pub const RELAY_GOAL: i64 = 5;
pub const RELAY_MISTAKES: i64 = 3;
pub const RELAY_SECONDS: i64 = 30;

pub fn is_four_hangul(w: &str) -> bool {
    let c: Vec<char> = w.chars().collect();
    c.len() == 4 && c.iter().all(|x| ('가'..='힣').contains(x))
}

/// shortcut: no dictionary lookup (none is bundled); a word is accepted if it is four Hangul syllables and chains correctly. Add a word list if operators see nonsense words.
pub fn relay_check(prev: &str, word: &str, used: &[String]) -> Result<(), &'static str> {
    if !is_four_hangul(word) { return Err("네 글자 한글 단어를 입력해 주세요."); }
    if word.chars().next() != prev.chars().last() { return Err("앞 단어의 마지막 글자로 시작해야 해요."); }
    if used.iter().any(|u| u == word) || word == prev { return Err("이미 나온 단어예요."); }
    Ok(())
}

// ---- timing device (A5): a marker sweeps back and forth; stop it inside the zone, three times ----
pub const TIMING: [(i64, f64, f64); 3] = [(3200, 0.40, 0.60), (2800, 0.28, 0.46), (2400, 0.60, 0.76)];

pub fn marker(elapsed_ms: i64, period_ms: i64) -> f64 {
    let ph = elapsed_ms.rem_euclid(period_ms) as f64 / period_ms as f64;
    if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 }
}

pub fn timing_hit(stage: usize, elapsed_ms: i64) -> bool {
    let (period, lo, hi) = TIMING[stage];
    let p = marker(elapsed_ms, period);
    p >= lo && p <= hi
}

// ---- stone tablet (B1): 9 pieces, touching edges must add up to 10 ----
/// Each piece is [top, right, bottom, left]. Built from a solved 3x3 grid, then shuffled by a fixed permutation.
pub fn tablet_pieces() -> Vec<[i32; 4]> {
    let h = [[3, 7], [2, 8], [6, 4], [9, 1], [5, 5], [7, 3]]; // right edge of left piece / left edge of right piece pairs are (a, 10-a)
    let v = [[4, 6], [8, 2], [1, 9], [3, 7], [6, 4], [2, 8]];
    let outer = [1, 5, 2, 8, 4, 9, 3, 6, 7, 0, 2, 5];
    let mut grid = [[[0i32; 4]; 3]; 3];
    let mut o = 0;
    let mut next = || { let x = outer[o % outer.len()]; o += 1; x };
    for r in 0..3 { for c in 0..3 {
        grid[r][c][0] = if r == 0 { next() } else { v[(r - 1) * 3 + c][1] };
        grid[r][c][3] = if c == 0 { next() } else { h[r * 2 + (c - 1)][1] };
        grid[r][c][1] = if c == 2 { next() } else { h[r * 2 + c][0] };
        grid[r][c][2] = if r == 2 { next() } else { v[r * 3 + c][0] };
    } }
    let solved: Vec<[i32; 4]> = grid.iter().flatten().copied().collect();
    let order = [5, 2, 8, 0, 6, 3, 1, 7, 4];
    order.iter().map(|&i| solved[i]).collect()
}

pub fn tablet_ok(placement: &[usize], pieces: &[[i32; 4]]) -> bool {
    if placement.len() != 9 { return false; }
    let mut seen = [false; 9];
    for &p in placement { if p >= 9 || seen[p] { return false; } seen[p] = true; }
    for r in 0..3 { for c in 0..3 {
        let a = pieces[placement[r * 3 + c]];
        if c < 2 && a[1] + pieces[placement[r * 3 + c + 1]][3] != 10 { return false; }
        if r < 2 && a[2] + pieces[placement[(r + 1) * 3 + c]][0] != 10 { return false; }
    } }
    true
}

// ---- pipes (B3): 5x5, player i rotates only column i; connect the left source to the right drain ----
pub const N: usize = 5;
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tile { pub corner: bool, pub rot: u8 }

/// Open sides as [north, east, south, west].
pub fn sides(t: Tile) -> [bool; 4] {
    if t.corner { let mut s = [false; 4]; s[t.rot as usize % 4] = true; s[(t.rot as usize + 1) % 4] = true; s }
    else if t.rot % 2 == 0 { [false, true, false, true] } else { [true, false, true, false] }
}

pub fn pipes_solved(g: &[[Tile; N]; N], start_row: usize) -> bool {
    let (mut r, mut c, mut entry) = (start_row as i32, 0i32, 3usize); // enter the first cell from the west
    for _ in 0..N * N + 1 {
        if r < 0 || c < 0 || r >= N as i32 || c >= N as i32 { return false; }
        let s = sides(g[r as usize][c as usize]);
        if !s[entry] { return false; }
        let exit = (0..4).find(|&d| d != entry && s[d]);
        let Some(exit) = exit else { return false };
        match exit { 0 => r -= 1, 1 => c += 1, 2 => r += 1, _ => c -= 1 }
        if c >= N as i32 && exit == 1 { return true; }
        entry = (exit + 2) % 4;
    }
    false
}

fn xorshift(s: &mut u64) -> u64 { *s ^= *s << 13; *s ^= *s >> 7; *s ^= *s << 17; *s }

/// A random puzzle that has a solution (the carved path) and does not start solved.
/// Returns (scrambled board, start row, the carved solution).
pub fn pipes_generate(mut seed: u64) -> ([[Tile; N]; N], usize, [[Tile; N]; N]) {
    seed |= 1;
    loop {
        let mut g = [[Tile { corner: false, rot: 0 }; N]; N];
        let start = (xorshift(&mut seed) % N as u64) as usize;
        let mut r = start;
        let mut entry = 3usize;
        for c in 0..N {
            let target = (xorshift(&mut seed) % N as u64) as usize;
            loop {
                let last_in_col = r == target;
                let exit = if last_in_col { 1 } else if target > r { 2 } else { 0 };
                let corner = (exit + 2) % 4 != entry;
                let rot = (0..4u8).find(|&k| { let s = sides(Tile { corner, rot: k }); s[entry] && s[exit] }).unwrap_or(0);
                g[r][c] = Tile { corner, rot };
                if last_in_col { entry = 3; break; }
                entry = (exit + 2) % 4;
                r = if exit == 2 { r + 1 } else { r - 1 };
            }
        }
        let solution = g;
        for row in g.iter_mut() { for t in row.iter_mut() { t.rot = ((t.rot as u64 + 1 + xorshift(&mut seed) % 3) % 4) as u8; } }
        if !pipes_solved(&g, start) { return (g, start, solution); }
    }
}

pub fn pipes_to_json(g: &[[Tile; N]; N]) -> Value { json!(g.iter().map(|row| row.iter().map(|t| json!([t.corner as u8, t.rot])).collect::<Vec<_>>()).collect::<Vec<_>>()) }
pub fn pipes_from_json(v: &Value) -> Option<[[Tile; N]; N]> {
    let mut g = [[Tile { corner: false, rot: 0 }; N]; N];
    for (r, row) in v.as_array()?.iter().enumerate().take(N) { for (c, t) in row.as_array()?.iter().enumerate().take(N) {
        g[r][c] = Tile { corner: t[0].as_i64()? != 0, rot: t[1].as_i64()? as u8 % 4 };
    } }
    Some(g)
}

// ---- similarity guess (B5) ----
/// Hand-tuned scores win over the model for the words players try first. Words in neither table fall back to a low character-overlap score.
const LEXICON: [(&str, i32); 52] = [
    ("팔찌", 95), ("실팔찌", 90), ("붉은실", 85), ("빨간실", 85), ("실", 80), ("털실", 72), ("끈", 70), ("매듭", 68), ("인연", 66), ("장신구", 65), ("손목", 62),
    ("액세서리", 62), ("팥", 60), ("부적", 60), ("이음", 58), ("소원", 58), ("목걸이", 55), ("구슬", 55), ("뜨개질", 55), ("연결", 55), ("선물", 52), ("반지", 50),
    ("리본", 50), ("약속", 50), ("우정", 48), ("맑음", 45), ("사랑", 44), ("하늘", 38), ("히나", 35), ("햇빛", 35), ("태양", 33), ("비", 30), ("소녀", 30),
    ("희생", 30), ("무지개", 30), ("기억", 28), ("우산", 28), ("팥죽", 28), ("구름", 25), ("팥빙수", 25), ("단팥", 22), ("별", 20), ("홍수", 20), ("물", 15),
    ("바다", 12), ("눈", 10), ("학교", 8), ("고양이", 6), ("강아지", 5), ("사과", 5), ("컴퓨터", 3), ("자동차", 3),
];

/// Word → score from a Korean sentence-embedding model (jhgan/ko-sroberta-multitask, run on a CBGPU GPU) over ~31k common words.
/// Score = 99 * (1 - ln(rank)/ln(N)) by cosine to the answer concept, so scores read like a percentile. Regenerate with deploy/gpu/embed.py.
static MODEL_SCORES: std::sync::OnceLock<std::collections::HashMap<&'static str, i32>> = std::sync::OnceLock::new();
fn model_scores() -> &'static std::collections::HashMap<&'static str, i32> {
    MODEL_SCORES.get_or_init(|| include_str!("../../data/similarity_b5.tsv").lines().filter_map(|l| { let (w, s) = l.split_once('\t')?; Some((w, s.trim().parse().ok()?)) }).collect())
}

pub fn similarity(answer: &str, guess: &str) -> (i32, bool) {
    if guess == answer { return (100, true); }
    if let Some((_, s)) = LEXICON.iter().find(|(w, _)| *w == guess) { return (*s, true); }
    if let Some(s) = model_scores().get(guess) { return (*s.min(&94), true); }
    let shared = guess.chars().filter(|c| answer.contains(*c)).count() as i32;
    ((5 + shared * 10).min(25), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_rules() {
        assert!(relay_check("바람소리", "소리마을", &[]).is_err()); // 소리마을: starts with 소, but last char of prev is 리
        assert!(relay_check("바람소리", "리본가방", &[]).is_ok());
        assert!(relay_check("바람소리", "리본", &[]).is_err());
        assert!(relay_check("바람소리", "리본가방", &["리본가방".into()]).is_err());
        assert!(RELAY_STARTS.iter().all(|w| is_four_hangul(w)) && RELAY_STARTS.len() >= 20);
    }

    #[test]
    fn marker_sweeps_back_and_forth() {
        assert_eq!(marker(0, 1000), 0.0);
        assert!((marker(500, 1000) - 1.0).abs() < 1e-9);
        assert!((marker(750, 1000) - 0.5).abs() < 1e-9);
        assert!(timing_hit(0, 800)); // 800/3200 -> phase .25 -> marker .5, inside .40-.60
        assert!(!timing_hit(0, 0));
    }

    #[test]
    fn tablet_has_a_solution_and_rejects_bad_boards() {
        let p = tablet_pieces();
        // find the placement by search; proves the generated puzzle is solvable
        fn solve(p: &[[i32; 4]], cur: &mut Vec<usize>) -> bool {
            if cur.len() == 9 { return tablet_ok(cur, p); }
            for i in 0..9 { if !cur.contains(&i) {
                cur.push(i);
                let n = cur.len() - 1; let (r, c) = (n / 3, n % 3);
                let fits = (c == 0 || p[cur[n - 1]][1] + p[i][3] == 10) && (r == 0 || p[cur[n - 3]][2] + p[i][0] == 10);
                if fits && solve(p, cur) { return true; }
                cur.pop();
            } }
            false
        }
        assert!(solve(&p, &mut vec![]));
        assert!(!tablet_ok(&[0, 1, 2, 3, 4, 5, 6, 7, 7], &p));
        assert!(!tablet_ok(&[0, 1, 2, 3, 4, 5, 6, 7], &p));
    }

    #[test]
    fn pipes_have_a_solution_and_start_unsolved() {
        for seed in 1..300u64 {
            let (g, start, solution) = pipes_generate(seed * 7919);
            assert!(!pipes_solved(&g, start));
            assert!(pipes_solved(&solution, start));
            let back = pipes_from_json(&pipes_to_json(&g)).unwrap();
            assert_eq!(back, g);
        }
    }

    #[test]
    fn similarity_scores() {
        assert_eq!(similarity("팥찌", "팥찌"), (100, true));
        assert_eq!(similarity("팥찌", "팔찌"), (95, true));
        assert!(model_scores().len() > 20000);
        let (s, known) = similarity("팥찌", "쀍쀍쀍");
        assert!(!known && s <= 25);
    }
}
