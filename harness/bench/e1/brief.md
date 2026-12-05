# Task: implement `Game::seat_copy`

The engine is a Rust workspace. One function, `Game::seat_copy` in `engine/crates/core/src/copy.rs`,
has had its body replaced by `todo!("e1: implement seat_copy")`. Re-implement it. Change no other
file. The tests in the `tests` module at the bottom of the same file are the judge; do not edit them.

Run, from the `engine/` folder (never build the whole workspace, it has a Bevy app and Python
bindings you do not need):

    cargo test -p optcg_core copy::

All five tests must pass, then `cargo test -p optcg_core` as a whole must pass.

## Signature and doc comment (kept as is)

    pub fn seat_copy(&self, seat: Seat, seed: u64) -> Game

The doc comment above it says: a copy as `seat` sees it. The cards in a hand, deck or face-down life
that `seat` doesn't know trade places at random, uid and card together, so a uid still names its real
card and tells `seat` nothing about where that card really is. Known cards keep their uid and place,
every place keeps its knowledge, and the copy gets a fresh random source so it can't replay the real
game's future shuffles.

The file already holds two constants, `RESEED` and `DEAL`, and the imports the old body used. Use
them. If an import or constant ends up unused, that is fine; add `#[allow(dead_code, unused_imports)]`
only if the build needs it.

## What "relabel" means

A game holds its cards in a list indexed by slot; every card has a `uid`. The copy is built by
choosing, for every slot, which uid it should hold, collecting that into a table `to` indexed by slot
(start from the identity: every slot keeps its own uid), cloning the game, and calling the existing
`Game::relabel(&to)`. `relabel` renames cards: each uid keeps its canonical card and each place keeps its state
(knowledge, rested, DON!!), so it swaps which cards sit in which places. Existing helpers you will want: `Game::slot(uid)`, `Game::card(uid)`,
`Game::zone_uids(owner, zone)`, `Seat::BOTH`, `Seat::index()`, `Rng::below`, `Rng::shuffle`,
`has_trigger(game, uid)`, and `Game::forget_picks(seat)`. Each card has per-seat knowledge in
`known[seat.index()]` with an `identity` flag (the seat knows which card it is) and a `position` flag
(the seat knows where it is).

## The rules, in order

1. **Own random source.** Make one fresh deal RNG: `Rng::new(seed ^ DEAL)`. All dealing below draws
   only from it, in the order described, for both owners. The reason for the salt: setup shuffles each
   deck in uid order with `Rng::new(game seed)`, and the deal shuffles its pool in uid order too, so an
   unsalted deal seeded with the game's seed would re-deal the real cards.
2. **Unknown cards trade places.** For each owner in `Seat::BOTH`, the cards that belong to that owner
   and whose identity `seat` does not know are "unknown". Their *places* are the positions those cards
   hold in that owner's Hand, Deck and Life zones (in that zone order, each zone in its own order).
   Their *pool* is the same set of uids collected by scanning all cards in uid order, never in place
   order, so the deal cannot depend on where the real cards sit. Shuffle the pool with the deal RNG and
   hand the shuffled uids to the places in order: each place's slot now holds the dealt uid.
   Both lists must have the same length. If not, panic with a message saying that the owner has a card
   unknown to `seat` in an open area.
3. **Trigger prompt case.** If the game is currently in the `Step::LifeTrigger { card, .. }` step and
   `seat` does not know the identity of that hit Life `card`, the phase tells `seat` the card has a
   [Trigger]. So, for the hit card's owner, before the ordinary shuffle: collect the pool indices whose
   card has a trigger (`has_trigger`), assert that there is at least one (message: the hit Life card
   itself has a [Trigger]), pick one of them with `deal.below(count)`, take that uid out of the pool and
   put it into the hit card's own slot, and drop the hit card from that owner's places. The remaining
   pool is shuffled over the remaining places as in rule 2. The other owner is dealt as in rule 2.
4. **Known identity, unknown place.** Cards that `seat` knows by identity but not by place (known
   identity, position flag false) still trade places, but only among themselves. Example: the
   opponent's Characters put at the bottom of the deck together. For each owner, for each of Hand, Deck
   and Life in that order, take that zone's such cards as the places; the pool is the same uids sorted
   ascending; shuffle the pool with the same deal RNG and deal it over the places in order.
5. **Known cards keep their uid and place.** A card `seat` knows by identity *and* position is never
   moved. Every place keeps its knowledge flags (`relabel` leaves each place's state where it is, so
   the cards swap places while the places keep their flags; do not edit flags yourself).
6. **Fresh random source for the copy.** After relabeling, the copy's own RNG field `rng` is replaced
   with `Rng::new(seed ^ RESEED)`, and `forget_picks(seat)` is called on the copy so it cannot replay
   what `seat` did not see. Return the copy.
7. The result depends on `(self, seat, seed)` only: the same inputs give the same copy.

## The five tests

All in `copy.rs`, under `#[cfg(test)]`:

- `seat_copy_rules_out_its_own_cards_names`: an effect rules out the name of a card in a hand that
  `seat` can't see; each copy must rule out the card *it dealt* to that place, not the real one.
- `seat_copy_checks_hold_on_scrambled_positions`: on a position pushed into states setup never
  reaches (face-down life, open areas, a revealed hand card, a looked-at top deck card), over many
  seeds and both seats: `assert_invariants` holds, `seat`'s view is unchanged, zone sizes and per-owner
  card counts match, and cards whose identity `seat` knows keep their uid and place where the test says so.
- `seat_copy_redeals_cards_known_but_not_placed_among_their_places`: rule 4 (all orders of the
  turned-up cards appear across seeds; their knowledge stays as it was).
- `seat_copy_redeals_face_down_life_for_both_owners`: rule 2 for both owners' Life cards.
- `seat_copy_randomness_comes_only_from_its_own_seed`: rules 1, 6 and 7. Two real games with different
  random states give copies whose later shuffles agree for the same seed and differ for another seed.

Read the tests before you write anything. The one case the tests do not drive directly is rule 3; it
matters all the same, so implement it.
