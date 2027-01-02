# Gardenfell

The worn edge of the grass around an object that a mod adds (`mgeHost64/src/renderer/statics/ground.rs`) takes two
things from Gardenfell, a grass tool for Morrowind by Robin Hjelte:

- The noise in three octaves, `cfbm` in `crates/gardenfell-scatter/src/poisson.rs`, with its numbers.
- The rule that one number between 0 and 1 is the chance that a tuft stays and also makes it smaller.

The crate `gardenfell-scatter` is under the MIT license. Its text is in [LICENSE.txt](LICENSE.txt).
