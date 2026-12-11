# Locking on to an ally or a spirit

Status: **Confirmed** on 2.7.2.0 for a summoned spirit: with the relation test answering "hostile" for team 47, the
lock-on camera locks on to the spirit. Co-op partners and the rest of the behavior are not tried. No third-party
mod that locks on to allies was found. Conventions: [research notes](../../../docs/research/README.md).

## Question

The game does not let the player lock on to a summoned spirit or a co-op partner. Could the mod allow it, so
the target panel shows an ally's health with no new drawing code? (`target.rs` reads `PlayerIns::locked_on_enemy`
whatever the handle belongs to.)

## Mechanism

The function that writes `PlayerIns +0x6B0` (RVA `0x717560` on 2.7.2.0, see [offsets.md](offsets.md)) is the
lock-on camera update. It picks a candidate like this:

1. It walks a list of candidates (`qword_143D71208 + 16`), those with bit 0 set in their flags byte (+0x75).
2. For each it calls `sub_14051B8B0(player, candidate)` (RVA `0x51B8B0`, call site `0x7179D6`) and skips the
   candidate when it returns 0 or when the candidate is the player.
3. It then requires the candidate within a range (a sum of three camera fields plus a per-candidate byte) and
   inside the view cone of the camera.

`sub_14051B8B0` reads the team type of both characters and calls a virtual function of
`off_143B2B3F0[79 * team_a][team_b]`: a table of 79 x 79 relation objects. It is most likely the "is hostile"
test, which would exclude the spirits (team 47) and the allies for being friendly, with no lock-on specific rule.

`sub_14051B8B0` has 18 callers on 2.7.2.0 (ten of them consecutive functions at `0x2D0630`..`0x2D0D20`, plus
`0x4498C0`, `0x452670`, `0x488B80`, `0x773B50`, `0x7786B0`, `0xB02480`, `0xE9C390`), so it cannot be patched
for the camera alone; the call site inside `0x717560` can.

The character flags `disable_lock_on` (bit 2 of `ChrCtrlModifierActionFlags`: "cannot be locked on to") may
also exclude a spirit while a TAE event sets it.

## Teams

`team_type` of a character, with the names of the `TEAM_TYPE` enum (Smithbox) and the `NpcParam` rows that carry it
by default (a character can change team at run time):

| Team | Name | Examples |
|---|---|---|
| 0 | None | wandering nobles and commoners |
| 2 | White Ghost | summonable characters (Millicent, Nepheli, Blaidd) |
| 6, 7 | Enemy, Boss | the bulk of enemies, bosses |
| 10 | Decoy | Torrent |
| 26 | Friendly NPC | merchants and their donkeys, Kalé, Patches |
| 27 | Hostile NPC | quest characters that may turn on the player |
| 28 | Co-op NPC | a few rows of Kalé, Millicent |
| 47 | Spirit Summon | spirits summoned with the bell |

## Verification

2.7.2.0, offline, only JourneyHUD loaded, a test build that let team 47 through, a spirit summoned with the
Spirit Calling Bell:

- The hook installs (`relation test hooked`).
- The camera locked on to the spirit. Spirits are in the candidate list, and `disable_lock_on` did not stop it.
- The log named the non-hostile teams that were candidates: 0, 1, 26 and 47. Only 47 was let through.
- Locked on to a Lone Wolf Ashes spirit, the target panel shows its health and posture bars, its effects and its weaknesses.

Not checked: that the bars follow the spirit's health when an enemy hits it, dropping the lock and switching targets with a spirit in range, a co-op partner's team (`Coop` and `ExtraTeams` are not tried in game), whether the player's
aimed actions turn toward the spirit.

## Config

`[LockOn]` names the teams that pass: `Spirits` (47), `FriendlyNPCs` (26), `HostileNPCs` (27) and `Coop` (2, 19, 20
and 28: summoned NPCs and the co-op teams), all off by default, and `ExtraTeams` for any other number (below 64).
The team of a Seamless Co-op partner is not measured: `Coop` names the teams a partner can have by the game's own
list, and `ExtraTeams` with the log's candidate teams settles it. The hook is installed at start and passes the game's answer through while none is on, so a change applies
at once (reload key or menu). With `Logging.StateChanges` the log names each team of a candidate the relation test rejected, once.

## Open risks

- With the lock on an ally, the player's aimed actions (spells, ranged attacks, a camera-facing attack) turn toward it;
  what they do to it is not checked (the player cannot damage a spirit).
- Only 2.7.2.0 was read; RVAs differ on other builds, so a patch needs an AOB (`scripts/ida/run.ps1 aob`).
- Under Seamless Co-op the lock of a partner is local only; its effect on the other machine is unknown.
