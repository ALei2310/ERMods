//! What the locked-on enemy is weak to, from its `NpcParam` row (`docs/weakness.md`): how it takes
//! each damage type, and the statuses that build up fastest on it.

use eldenring::cs::{NpcParam, SoloParamRepository};
use fromsoftware_shared::FromStatic;

use crate::settings;

/// The damage types shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Damage {
    Standard,
    Slash,
    Strike,
    Pierce,
    Magic,
    Fire,
    Lightning,
    Holy,
}

const PHYSICAL: [Damage; 4] = [Damage::Standard, Damage::Slash, Damage::Strike, Damage::Pierce];
const AFFINITY: [Damage; 4] = [Damage::Magic, Damage::Fire, Damage::Lightning, Damage::Holy];

/// How far a rate has to be from 1 to count as a weakness or a resistance.
const NEUTRAL_BAND: f32 = 0.001;

#[derive(Clone, Debug)]
pub struct Weakness {
    /// `(type, level)`: above 0 it is a weakness, below 0 a resistance, and the further from 0 the
    /// further the rate is from 1 among the types of its group. Weaknesses first, strongest first,
    /// then the resistances, the mildest first, then the neutral types (level 0).
    pub physical: Vec<(Damage, i8)>,
    /// The same for magic, fire, lightning and holy.
    pub affinity: Vec<(Damage, i8)>,
    /// `(index into target::BUILDUP, immune)`: the fastest to build up first, the immune last
    /// (left out when `Target.Weakness.Immune` is off).
    pub statuses: Vec<(usize, bool)>,
}

impl std::fmt::Display for Weakness {
    /// One line for the log, empty parts left out:
    /// `physical weak Slash x2, Standard; affinity resist Magic; statuses poison, bleed; immune sleep`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts = Vec::new();
        for (group, list) in [("physical", &self.physical), ("affinity", &self.affinity)] {
            for (side, weak) in [("weak", true), ("resist", false)] {
                let names: Vec<String> = list
                    .iter()
                    .filter(|&&(_, level)| level != 0 && (level > 0) == weak)
                    .map(|&(damage, level)| match level.unsigned_abs() {
                        1 => format!("{damage:?}"),
                        n => format!("{damage:?} x{n}"),
                    })
                    .collect();
                if !names.is_empty() {
                    parts.push(format!("{group} {side} {}", names.join(", ")));
                }
            }
        }
        for (label, immune) in [("statuses", false), ("immune", true)] {
            let names: Vec<&str> = self
                .statuses
                .iter()
                .filter(|&&(_, is_immune)| is_immune == immune)
                .map(|&(kind, _)| crate::target::BUILDUP[kind])
                .collect();
            if !names.is_empty() {
                parts.push(format!("{label} {}", names.join(", ")));
            }
        }
        if parts.is_empty() {
            return f.write_str("nothing to show");
        }
        f.write_str(&parts.join("; "))
    }
}

/// The weakness of `NpcParam` row `npc_param_id`; `None` when every row of icons is off or the row
/// cannot be read.
pub fn read(npc_param_id: i32) -> Option<Weakness> {
    if !settings::weak_physical() && !settings::weak_affinity() && !settings::weak_statuses() {
        return None;
    }
    // SAFETY: the accessor returns `Err` while the singleton does not exist.
    let repo = unsafe { SoloParamRepository::instance() }.ok()?;
    let row = repo.get::<NpcParam>(u32::try_from(npc_param_id).ok()?)?;
    let mut statuses = rank_statuses([
        row.resist_poison(),
        row.resist_desease(),
        row.resist_blood(),
        row.resist_curse(),
        row.resist_freeze(),
        row.resist_sleep(),
        row.resist_madness(),
    ]);
    if !settings::weak_immune() {
        statuses.retain(|&(_, immune)| !immune);
    }
    Some(Weakness {
        physical: pick_damage(
            &PHYSICAL,
            &[
                row.neutral_damage_cut_rate(),
                row.slash_damage_cut_rate(),
                row.blow_damage_cut_rate(),
                row.thrust_damage_cut_rate(),
            ],
        ),
        affinity: pick_damage(
            &AFFINITY,
            &[
                row.magic_damage_cut_rate(),
                row.fire_damage_cut_rate(),
                row.thunder_damage_cut_rate(),
                row.dark_damage_cut_rate(),
            ],
        ),
        statuses,
    })
}

/// The weaknesses and resistances among `rates` (one for each of `types`), each with its level: the
/// distinct distances from 1 on a side are ranked, the nearest being level 1; the types at 1 follow
/// with level 0.
fn pick_damage(types: &[Damage], rates: &[f32]) -> Vec<(Damage, i8)> {
    // How far each type is from 1 on the weak side (`sign` 1) or the resisted side (`sign` -1).
    let away = |sign: f32| -> Vec<(Damage, f32)> {
        types
            .iter()
            .zip(rates)
            .map(|(&damage, rate)| (damage, (rate - 1.0) * sign))
            .filter(|&(_, away)| away > NEUTRAL_BAND)
            .collect()
    };
    let level = |side: &[(Damage, f32)], away: f32| -> i8 {
        let mut nearer: Vec<f32> = side
            .iter()
            .map(|&(_, other)| other)
            .filter(|&other| other < away - NEUTRAL_BAND)
            .collect();
        nearer.sort_by(f32::total_cmp);
        nearer.dedup_by(|a, b| (*a - *b).abs() < NEUTRAL_BAND);
        nearer.len() as i8 + 1
    };
    let (mut weak, mut resist) = (away(1.0), away(-1.0));
    weak.sort_by(|a, b| b.1.total_cmp(&a.1));
    resist.sort_by(|a, b| a.1.total_cmp(&b.1));
    let weak_levels = weak.iter().map(|&(damage, away)| (damage, level(&weak, away)));
    let resist_levels = resist.iter().map(|&(damage, away)| (damage, -level(&resist, away)));
    let neutral = types
        .iter()
        .zip(rates)
        .filter(|&(_, rate)| (rate - 1.0).abs() <= NEUTRAL_BAND)
        .map(|(&damage, _)| (damage, 0));
    weak_levels.chain(resist_levels).chain(neutral).collect()
}

/// `resists` in the order of `target::BUILDUP`; one from `Target.ImmuneAt` up is immunity, 0 is a row
/// that has no status at all.
fn rank_statuses(resists: [u16; 7]) -> Vec<(usize, bool)> {
    let immune_at = settings::immune_at();
    let mut open: Vec<(usize, u16)> = resists
        .into_iter()
        .enumerate()
        .filter(|&(_, resist)| resist != 0 && i32::from(resist) < immune_at)
        .collect();
    open.sort_by_key(|&(kind, resist)| (resist, kind));
    let immune =
        resists.into_iter().enumerate().filter(|&(_, resist)| i32::from(resist) >= immune_at);
    open.into_iter()
        .map(|(kind, _)| (kind, false))
        .chain(immune.map(|(kind, _)| (kind, true)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_enemy_weak_to_one_type_marks_it_and_puts_the_neutral_ones_last() {
        // A soldier: lightning 1.2, the rest 1.0.
        assert_eq!(
            pick_damage(&AFFINITY, &[1.0, 1.0, 1.2, 1.0]),
            vec![(Damage::Lightning, 1), (Damage::Magic, 0), (Damage::Fire, 0), (Damage::Holy, 0)]
        );
    }

    #[test]
    fn an_enemy_that_resists_everything_marks_every_type() {
        // A boss: magic and holy 0.6, fire and lightning 0.8.
        assert_eq!(
            pick_damage(&AFFINITY, &[0.6, 0.8, 0.8, 0.6]),
            vec![
                (Damage::Fire, -1),
                (Damage::Lightning, -1),
                (Damage::Magic, -2),
                (Damage::Holy, -2)
            ]
        );
    }

    #[test]
    fn weaknesses_come_first_and_the_stronger_the_higher_the_level() {
        assert_eq!(
            pick_damage(&AFFINITY, &[1.4, 2.0, 1.1, 0.8]),
            vec![(Damage::Fire, 3), (Damage::Magic, 2), (Damage::Lightning, 1), (Damage::Holy, -1)]
        );
    }

    #[test]
    fn the_physical_types_are_ranked_apart_from_the_others() {
        // Slash 1.4, strike 1.1, pierce 0.65, standard 1.0.
        assert_eq!(
            pick_damage(&PHYSICAL, &[1.0, 1.4, 1.1, 0.65]),
            vec![
                (Damage::Slash, 2),
                (Damage::Strike, 1),
                (Damage::Pierce, -1),
                (Damage::Standard, 0)
            ]
        );
    }

    #[test]
    fn the_log_line_names_what_is_weak_and_resisted_and_leaves_empty_parts_out() {
        let weakness = Weakness {
            physical: vec![(Damage::Slash, 2), (Damage::Standard, 1), (Damage::Pierce, -1)],
            affinity: vec![(Damage::Magic, -2), (Damage::Fire, 0)],
            statuses: vec![(0, false), (2, false), (5, true)],
        };
        assert_eq!(
            weakness.to_string(),
            "physical weak Slash x2, Standard; physical resist Pierce; affinity resist Magic x2; statuses poison, bleed; immune sleep"
        );
        let empty = Weakness { physical: Vec::new(), affinity: Vec::new(), statuses: Vec::new() };
        assert_eq!(empty.to_string(), "nothing to show");
    }

    #[test]
    fn equal_types_are_all_neutral() {
        assert!(pick_damage(&AFFINITY, &[1.0; 4]).iter().all(|&(_, level)| level == 0));
    }

    #[test]
    fn statuses_go_from_the_easiest_to_the_immune_ones() {
        // A soldier: poison and rot 84, bleed, frost and sleep 112, blight and madness immune.
        assert_eq!(
            rank_statuses([84, 84, 112, 999, 112, 112, 999]),
            vec![(0, false), (1, false), (2, false), (4, false), (5, false), (3, true), (6, true)]
        );
    }

    #[test]
    fn an_immune_status_is_marked_and_comes_last() {
        assert_eq!(
            rank_statuses([999, 154, 84, 999, 252, 154, 999]),
            vec![(2, false), (1, false), (5, false), (4, false), (0, true), (3, true), (6, true)]
        );
    }

    #[test]
    fn a_status_the_enemy_can_suffer_comes_before_the_immune_ones() {
        assert_eq!(
            rank_statuses([999, 999, 999, 100, 999, 999, 50])[..2],
            [(6, false), (3, false)]
        );
    }

    #[test]
    fn a_status_with_no_resistance_value_is_left_out() {
        assert_eq!(rank_statuses([0, 84, 84, 999, 84, 84, 0]).len(), 5);
    }
}
