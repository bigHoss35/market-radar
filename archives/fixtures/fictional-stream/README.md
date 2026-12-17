# Fictional automated stream

This directory is a deterministic, non-resolving source used to exercise the
always-on connector, change capture, crash recovery, tiering, and UI health
views without credentials or real market data.

The stream is append-shaped and strictly cursor ordered. It is deliberately
small enough to audit by hand. Every record is an observation, not a verified
claim, prediction, recommendation, or trading instruction.
