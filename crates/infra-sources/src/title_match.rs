//! Casamento de títulos entre sites diferentes (comick, vortexscans).
//!
//! Títulos variam muito ("The Greatest Estate Developer" vs "The Greatest Estate
//! Designer"), então comparamos todas as combinações de título principal e
//! alternativos e ficamos com a maior similaridade.

/// Similaridade mínima para considerar que é a mesma obra.
pub const MATCH_THRESHOLD: f64 = 0.85;

/// Normaliza: minúsculas, sem pontuação, sem sufixos como "(Manhwa)".
pub fn normalize(title: &str) -> String {
    let lower = title.to_lowercase();
    let without_tags: String = {
        let mut out = String::with_capacity(lower.len());
        let mut depth = 0u32;
        for ch in lower.chars() {
            match ch {
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                _ if depth == 0 => out.push(ch),
                _ => {}
            }
        }
        out
    };
    without_tags
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Minúsculas e só letras/números, mantendo o conteúdo entre parênteses.
fn normalize_full(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Similaridade entre 0 e 1.
///
/// - 1.0: títulos iguais (ignorando maiúsculas e pontuação);
/// - 0.97: iguais só depois de remover sufixos entre parênteses
///   ("Solo Leveling" × "Solo Leveling (Book Version)"), para a versão exata vencer;
/// - até 0.96: semelhança aproximada.
pub fn similarity(a: &str, b: &str) -> f64 {
    let (fa, fb) = (normalize_full(a), normalize_full(b));
    if fa.is_empty() || fb.is_empty() {
        return 0.0;
    }
    if fa == fb {
        return 1.0;
    }
    let (sa, sb) = (normalize(a), normalize(b));
    if !sa.is_empty() && sa == sb {
        return 0.97;
    }
    let fuzzy = strsim::jaro_winkler(&sa, &sb).max(strsim::normalized_levenshtein(&sa, &sb));
    fuzzy.min(0.96)
}

/// Melhor similaridade entre dois conjuntos de títulos.
pub fn best_score<A: AsRef<str>, B: AsRef<str>>(ours: &[A], theirs: &[B]) -> f64 {
    ours.iter()
        .flat_map(|a| theirs.iter().map(move |b| similarity(a.as_ref(), b.as_ref())))
        .fold(0.0, f64::max)
}

/// Escolhe o melhor candidato acima do limite. `candidates` = (títulos do candidato, valor).
pub fn pick_best<'a, T>(ours: &[String], candidates: &'a [(Vec<String>, T)]) -> Option<(&'a T, f64)> {
    pick_best_by(ours, candidates, |_| 0)
}

/// Como [`pick_best`], mas desempata notas iguais por `tiebreak` (ex.: popularidade).
pub fn pick_best_by<'a, T>(
    ours: &[String],
    candidates: &'a [(Vec<String>, T)],
    tiebreak: impl Fn(&T) -> u64,
) -> Option<(&'a T, f64)> {
    candidates
        .iter()
        .map(|(titles, v)| (v, best_score(ours, titles)))
        .filter(|(_, s)| *s >= MATCH_THRESHOLD)
        .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| tiebreak(a.0).cmp(&tiebreak(b.0))))
}

/// Slug no estilo vortexscans: minúsculas, hífens, mantém apóstrofos.
pub fn slugify_keep_apostrophe(title: &str) -> String {
    let base: String = title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' })
        .collect();
    base.split_whitespace().collect::<Vec<_>>().join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(
            normalize("Omniscient Reader's Viewpoint (Manhwa)"),
            "omniscient reader s viewpoint"
        );
    }

    #[test]
    fn matches_close_titles() {
        assert!(similarity("The Greatest Estate Developer", "The greatest estate developer!") > 0.99);
        assert!(similarity("Solo Leveling", "The Beginning After the End") < MATCH_THRESHOLD);
    }

    #[test]
    fn picks_best() {
        let ours = vec!["Omniscient Reader".to_owned()];
        let cands = vec![
            (vec!["Omniscient Reader's Viewpoint".to_owned()], 1),
            (
                vec!["Omniscient Reader".to_owned(), "Jeonjijeok Dokja Sijeom".to_owned()],
                2,
            ),
        ];
        assert_eq!(pick_best(&ours, &cands).map(|(v, _)| *v), Some(2));
    }

    #[test]
    fn exact_version_beats_suffixed_one() {
        let ours = vec!["Solo Leveling".to_owned()];
        let cands = vec![
            (vec!["Solo Leveling (Book Version)".to_owned()], ("book", 49)),
            (
                vec![
                    "I am the only the one who levels up".to_owned(),
                    "Solo Leveling".to_owned(),
                ],
                ("webtoon", 1),
            ),
        ];
        assert_eq!(
            pick_best_by(&ours, &cands, |(_, pop)| *pop).map(|(v, _)| v.0),
            Some("webtoon")
        );
    }

    #[test]
    fn tie_goes_to_most_popular() {
        let ours = vec!["Solo Leveling".to_owned()];
        let cands = vec![
            (vec!["Solo Leveling".to_owned()], 10_u64),
            (vec!["Solo Leveling".to_owned()], 90_000),
        ];
        assert_eq!(pick_best_by(&ours, &cands, |p| *p).map(|(v, _)| *v), Some(90_000));
    }

    #[test]
    fn slug() {
        assert_eq!(
            slugify_keep_apostrophe("Barbarian's Adventure in a Fantasy World"),
            "barbarian's-adventure-in-a-fantasy-world"
        );
    }
}
