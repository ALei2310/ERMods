//! Lets the lock-on camera pick the characters of the teams `LockOn` names. The camera asks the
//! game's team relation test whether a candidate is hostile; this hook answers yes for those
//! teams. It is installed at start and passes the answer through while no team is named, so the
//! settings apply at once. Findings: `docs/lock_on_allies.md`.
//!
//! With `Logging.StateChanges` the log names each team of a candidate the relation test rejected,
//! once: a spirit that stands near shows up as team 47 if it is in the candidate list.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use eldenring::cs::ChrIns;
use shared::{codepatch, logger, memscan};

use crate::config::{self, LockOn};

/// `test byte [rdi+75h],1` of the candidate loop of the lock-on camera update, up to the
/// `call` of the relation test, unique on 2.6.2.0 to 2.7.2.0.
const PATTERN: &str = "f6 47 75 01 0f 84 ?? ?? ?? ?? 48 8b cf e8 ?? ?? ?? ?? 4c 8b f0 48 85 c0 0f 84 ?? ?? ?? ?? 48 8b d0 49 8b cf e8 ?? ?? ?? ??";
const CALL_AT: usize = 36;

/// `TEAM_TYPE` values: Friendly NPC, Hostile NPC, Spirit Summon.
const FRIENDLY_NPC: u8 = 26;
const HOSTILE_NPC: u8 = 27;
const SPIRIT_SUMMON: u8 = 47;
/// White Ghost (summoned NPCs), Host, Co-op and Co-op NPC.
const COOP: [u8; 4] = [2, 19, 20, 28];

type RelationTest = unsafe extern "C" fn(player: usize, chr: usize) -> u64;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static NAMED: AtomicU64 = AtomicU64::new(0);
static EXTRA: AtomicU64 = AtomicU64::new(0);
static REJECTED: AtomicU64 = AtomicU64::new(0);

/// Runs inside the game's lock-on camera: no allocation, no lock, no panic.
unsafe extern "C" fn relation_hook(player: usize, chr: usize) -> u64 {
    // SAFETY: `ORIGINAL` holds the destination of the patched call before the patch is made.
    let original: RelationTest = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    // SAFETY: the arguments are the ones the game passed to the function this replaces.
    let result = unsafe { original(player, chr) };
    if result as u8 != 0 || chr == 0 {
        return result;
    }
    // SAFETY: `chr` is a live character of the camera's candidate list.
    let team = unsafe {
        std::ptr::read_unaligned((chr + std::mem::offset_of!(ChrIns, team_type)) as *const u8)
    };
    if team >= 64 {
        return result;
    }
    REJECTED.fetch_or(1 << team, Ordering::Relaxed);
    let allowed = NAMED.load(Ordering::Relaxed) | EXTRA.load(Ordering::Relaxed);
    if allowed >> team & 1 != 0 { 1 } else { result }
}

pub fn set_teams(settings: &LockOn) {
    set_spirits(settings.spirits as u8);
    set_friendly_npcs(settings.friendly_npcs as u8);
    set_hostile_npcs(settings.hostile_npcs as u8);
    set_coop(settings.coop as u8);
    let extra = settings
        .extra_teams
        .iter()
        .filter(|&&team| team < 64)
        .fold(0, |mask, &team| mask | 1 << team);
    EXTRA.store(extra, Ordering::Relaxed);
}

fn set_teams_named(teams: &[u8], on: bool) {
    let mask = teams.iter().fold(0, |mask, &team| mask | 1 << team);
    if on {
        NAMED.fetch_or(mask, Ordering::Relaxed);
    } else {
        NAMED.fetch_and(!mask, Ordering::Relaxed);
    }
}

pub fn set_spirits(value: u8) {
    set_teams_named(&[SPIRIT_SUMMON], value != 0);
}

pub fn set_friendly_npcs(value: u8) {
    set_teams_named(&[FRIENDLY_NPC], value != 0);
}

pub fn set_hostile_npcs(value: u8) {
    set_teams_named(&[HOSTILE_NPC], value != 0);
}

pub fn set_coop(value: u8) {
    set_teams_named(&COOP, value != 0);
}

pub fn install() {
    std::thread::spawn(|| {
        let Some(anchor) = memscan::wait_for_pattern_in_module(
            PATTERN,
            Duration::from_millis(500),
            Duration::from_secs(60),
        ) else {
            logger::error("LockOn: pattern not found");
            return;
        };
        // SAFETY: the offset stays inside the matched game code.
        let site = unsafe { anchor.add(CALL_AT) };
        // SAFETY: reads the 5 bytes of a call found in the game image.
        let Some(original) = (unsafe { codepatch::rel32_target(site) }) else {
            logger::error("LockOn: site is not a call");
            return;
        };
        ORIGINAL.store(original as usize, Ordering::Release);
        let stub = codepatch::absolute_jmp(relation_hook as *const () as usize as u64);
        // SAFETY: `site` is the scanned call; the stub jumps to a function with the callee's signature.
        if unsafe { codepatch::redirect_rel32(site, &stub) }.is_none() {
            logger::error("LockOn: the call could not be redirected");
            return;
        }
        logger::log("LockOn: relation test hooked");

        let mut reported = 0;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if !config::get().logging.state_changes {
                continue;
            }
            let seen = REJECTED.load(Ordering::Relaxed);
            for team in (0..64).filter(|team| (seen & !reported) >> team & 1 != 0) {
                logger::log(&format!("LockOn: team {team} was a candidate, not hostile"));
            }
            reported = seen;
        }
    });
}
