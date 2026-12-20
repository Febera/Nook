//! Regras puras de limpeza do cache de páginas (sem disco, sem relógio: fácil de testar).
//!
//! Quem apaga de verdade é o `ImageCache`; aqui só se decide *até onde* manter.

use domain::ChapterNumber;

/// Quantos capítulos antes do atual continuam no cache (a margem para voltar uma página).
pub const KEEP_BEHIND: usize = 1;

/// Ordem de leitura do mangá: capítulos crescentes, sem os decimais se `skip_decimals`.
/// O capítulo aberto agora sempre entra, mesmo decimal (foi escolhido à mão na lista).
pub fn reading_order(
    mut numbers: Vec<ChapterNumber>,
    skip_decimals: bool,
    current: ChapterNumber,
) -> Vec<ChapterNumber> {
    if skip_decimals {
        numbers.retain(|n| n.is_whole() || *n == current);
    }
    numbers.sort();
    numbers.dedup();
    numbers
}

/// Capítulo mais antigo que ainda deve ficar no cache; tudo **antes** dele pode sair.
///
/// Lendo o 5 com margem 1, o 4 fica e o 3 (e os anteriores) saem.
/// `None` = ainda não há nada para soltar (início da leitura).
/// `order` precisa estar em ordem crescente (use [`reading_order`]).
pub fn keep_from(order: &[ChapterNumber], current: ChapterNumber, keep_behind: usize) -> Option<ChapterNumber> {
    // Posição do capítulo atual = quantos capítulos vêm antes dele.
    let idx = order.partition_point(|c| *c < current);
    order.get(idx.checked_sub(keep_behind)?).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(v: f64) -> ChapterNumber {
        ChapterNumber::new(v).unwrap()
    }

    fn nums(v: &[f64]) -> Vec<ChapterNumber> {
        v.iter().map(|x| n(*x)).collect()
    }

    #[test]
    fn reading_5_keeps_4_and_frees_3() {
        let order = reading_order(nums(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]), false, n(5.0));
        assert_eq!(keep_from(&order, n(5.0), KEEP_BEHIND), Some(n(4.0)));
    }

    #[test]
    fn nothing_to_free_at_the_start() {
        let order = reading_order(nums(&[1.0, 2.0, 3.0]), false, n(1.0));
        assert_eq!(keep_from(&order, n(1.0), KEEP_BEHIND), None);
        assert_eq!(keep_from(&order, n(2.0), KEEP_BEHIND), Some(n(1.0)));
    }

    #[test]
    fn decimals_count_as_chapters_unless_skipped() {
        let all = nums(&[3.0, 4.0, 4.5, 5.0]);
        let with = reading_order(all.clone(), false, n(5.0));
        assert_eq!(keep_from(&with, n(5.0), 1), Some(n(4.5)), "o 4.5 é o capítulo anterior");
        let without = reading_order(all, true, n(5.0));
        assert_eq!(without, nums(&[3.0, 4.0, 5.0]));
        assert_eq!(keep_from(&without, n(5.0), 1), Some(n(4.0)));
    }

    #[test]
    fn a_decimal_opened_by_hand_stays_in_the_order() {
        let order = reading_order(nums(&[2.0, 2.5, 3.0]), true, n(2.5));
        assert_eq!(order, nums(&[2.0, 2.5, 3.0]));
        assert_eq!(keep_from(&order, n(2.5), 1), Some(n(2.0)));
    }
}
