//! Final judgement (기획서 V-3). Pure so the decision tree is testable without a database.
use serde::Serialize;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice { Rescue, Solidarity }

#[derive(Clone, Debug)]
pub struct Kingdom {
    pub id: i64,
    pub score: i64,
    pub choice: Option<Choice>,
    pub truth: bool,
    pub autonomy: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Ending { A, B, C, D }

#[derive(Debug, Serialize)]
pub struct Verdict {
    pub endings: Vec<(i64, Ending)>,
    /// (kingdom id, points, reason)
    pub bonuses: Vec<(i64, i64, &'static str)>,
}

pub const GAUGE_LIMIT: f64 = 100.0;
const BETRAYAL_BONUS: i64 = 1500;
const COEXIST_BONUS: i64 = 1000;

pub fn resolve(gauge: f64, kingdoms: &[Kingdom]) -> Verdict {
    let all = |e: Ending| kingdoms.iter().map(|k| (k.id, e)).collect::<Vec<_>>();
    // ① the disaster gauge is full: nobody survives
    if gauge >= GAUGE_LIMIT { return Verdict { endings: all(Ending::D), bonuses: vec![] }; }
    let unanimous = !kingdoms.is_empty() && kingdoms.iter().all(|k| k.choice == Some(Choice::Solidarity));
    if unanimous {
        // ② all in solidarity and every truth revealed → coexistence; ③ truths missing → all perish
        return if kingdoms.iter().all(|k| k.truth) {
            Verdict { endings: all(Ending::C), bonuses: kingdoms.iter().map(|k| (k.id, COEXIST_BONUS, "공존")).collect() }
        } else {
            Verdict { endings: all(Ending::D), bonuses: vec![] }
        };
    }
    // ④ rescue requested while another kingdom stood for solidarity = betrayal bonus
    let any_solidarity = kingdoms.iter().any(|k| k.choice == Some(Choice::Solidarity));
    let bonuses: Vec<_> = kingdoms.iter()
        .filter(|k| any_solidarity && k.choice == Some(Choice::Rescue))
        .map(|k| (k.id, BETRAYAL_BONUS, "배신")).collect();
    let total = |k: &Kingdom| k.score + bonuses.iter().filter(|b| b.0 == k.id).map(|b| b.1).sum::<i64>();
    // Highest 총애 wins rescue; ties go to the earlier (lower id) kingdom, deterministic on purpose.
    let top = kingdoms.iter().max_by_key(|k| (total(k), std::cmp::Reverse(k.id))).map(|k| k.id);
    let endings = kingdoms.iter().map(|k| {
        let e = if Some(k.id) == top { Ending::A } else if k.autonomy { Ending::B } else { Ending::D };
        (k.id, e)
    }).collect();
    Verdict { endings, bonuses }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn k(id: i64, score: i64, choice: Option<Choice>, truth: bool, autonomy: bool) -> Kingdom { Kingdom { id, score, choice, truth, autonomy } }
    fn ending(v: &Verdict, id: i64) -> Ending { v.endings.iter().find(|e| e.0 == id).unwrap().1 }
    use Choice::*;

    #[test]
    fn full_gauge_destroys_everyone() {
        let v = resolve(100.0, &[k(1, 9, Some(Solidarity), true, true), k(2, 5, Some(Solidarity), true, true)]);
        assert!(v.endings.iter().all(|e| e.1 == Ending::D));
    }
    #[test]
    fn unanimous_solidarity_with_all_truths_coexists_and_pays() {
        let ks = [k(1, 0, Some(Solidarity), true, false), k(2, 0, Some(Solidarity), true, false), k(3, 0, Some(Solidarity), true, false)];
        let v = resolve(10.0, &ks);
        assert!(v.endings.iter().all(|e| e.1 == Ending::C));
        assert_eq!(v.bonuses.len(), 3);
    }
    #[test]
    fn unanimous_solidarity_missing_a_truth_destroys_everyone() {
        let ks = [k(1, 0, Some(Solidarity), true, true), k(2, 0, Some(Solidarity), false, true), k(3, 0, Some(Solidarity), true, true)];
        assert!(resolve(10.0, &ks).endings.iter().all(|e| e.1 == Ending::D));
    }
    #[test]
    fn betrayal_bonus_can_flip_first_place() {
        let ks = [k(1, 5000, Some(Solidarity), true, true), k(2, 4000, Some(Rescue), true, true), k(3, 1000, Some(Solidarity), true, false)];
        let v = resolve(10.0, &ks);
        assert_eq!(v.bonuses, vec![(2, 1500, "배신")]);
        assert_eq!(ending(&v, 2), Ending::A);
        assert_eq!(ending(&v, 1), Ending::B); // autonomy met
        assert_eq!(ending(&v, 3), Ending::D); // no autonomy
    }
    #[test]
    fn no_betrayal_when_nobody_chose_solidarity() {
        let ks = [k(1, 10, Some(Rescue), true, false), k(2, 20, Some(Rescue), true, false)];
        let v = resolve(0.0, &ks);
        assert!(v.bonuses.is_empty());
        assert_eq!((ending(&v, 2), ending(&v, 1)), (Ending::A, Ending::D));
    }
    #[test]
    fn score_tie_is_deterministic() {
        let ks = [k(2, 10, None, false, false), k(1, 10, None, false, false)];
        assert_eq!(ending(&resolve(0.0, &ks), 1), Ending::A);
    }
}
